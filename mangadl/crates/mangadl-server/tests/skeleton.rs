//! Каркас: health без авторизации, version-gate, AuthUser, публичные маршруты,
//! хук отзыва, именованные миграции модулей.
use axum::{routing::get, Router};
use mangadl_server::auth::RevokeCtx;
use mangadl_server::db::{migrate, Migration};
use mangadl_server::modules::{modules, Module};
use mangadl_server::state::AppState;
use mangadl_server::testkit::TestServer;
use mangadl_server::{ApiError, AuthUser};

#[tokio::test]
async fn health_needs_no_auth_and_no_version() {
    let srv = TestServer::start().await;
    let r = reqwest::get(format!("{}/v1/health", srv.base))
        .await
        .unwrap();
    assert_eq!(r.status(), 200);
    let h: mangadl_sync::Health = r.json().await.unwrap();
    assert_eq!(h.min_client, "0.0.0");
}

#[tokio::test]
async fn old_client_gets_426_and_bad_session_401() {
    let srv = TestServer::start_with(|c| c.min_client = "1.0.0".into()).await;
    let s = srv.session("a@x.io", "pc");
    let r = srv.client(&s.token).version("0.9.0").get("/v1/me").await;
    assert_eq!(r.status(), 426);
    let body: mangadl_sync::ErrorBody = r.json().await.unwrap();
    assert_eq!(body.error, "upgrade_required");
    let r = srv.client("bad").version("1.0.0").get("/v1/me").await;
    assert_eq!(r.status(), 401);
    let me: mangadl_sync::Me = srv
        .client(&s.token)
        .get("/v1/me")
        .await
        .json()
        .await
        .unwrap();
    assert_eq!((me.email.as_str(), me.id), ("a@x.io", s.user_id));
}

#[tokio::test]
async fn min_client_from_db_overrides_env() {
    let srv = TestServer::start().await;
    srv.state
        .db
        .lock()
        .execute(
            "INSERT INTO server_meta(key, value) VALUES ('min_client', '2.0.0')",
            [],
        )
        .unwrap();
    let s = srv.session("a@x.io", "pc");
    assert_eq!(
        srv.client(&s.token)
            .version("1.9.9")
            .get("/v1/me")
            .await
            .status(),
        426
    );
}

#[tokio::test]
async fn session_slides_on_each_request() {
    let srv = TestServer::start().await;
    let s = srv.session("a@x.io", "pc");
    srv.set_now(1_000_000);
    assert_eq!(srv.client(&s.token).get("/v1/me").await.status(), 200);
    let exp: i64 = srv
        .state
        .db
        .lock()
        .query_row("SELECT expires_at FROM sessions", [], |r| r.get(0))
        .unwrap();
    assert_eq!(exp, 1_000_000 + mangadl_server::auth::SESSION_TTL_MS);
}

fn whoami() -> Router<AppState> {
    Router::new().route(
        "/v1/test/whoami",
        get(|u: AuthUser| async move { u.device_id }),
    )
}

fn open() -> Router<AppState> {
    Router::new().route("/v1/test/open", get(|| async { "ok" }))
}

#[tokio::test]
async fn extra_module_routes_see_auth_user() {
    let srv = TestServer::start_with_modules(|m| {
        m.push(Module {
            name: "ext",
            routes: whoami,
            ..Module::EMPTY
        })
    })
    .await;
    let s = srv.session("a@x.io", "pc");
    let r = srv.client(&s.token).get("/v1/test/whoami").await;
    assert_eq!(r.text().await.unwrap(), s.device_id);
}

#[tokio::test]
async fn public_routes_skip_version_gate() {
    let srv = TestServer::start_with_modules(|m| {
        m.push(Module {
            name: "ext",
            public_routes: open,
            ..Module::EMPTY
        })
    })
    .await;
    srv.state
        .db
        .lock()
        .execute(
            "INSERT INTO server_meta(key, value) VALUES ('min_client', '9.0.0')",
            [],
        )
        .unwrap();
    let r = reqwest::get(format!("{}/v1/test/open", srv.base))
        .await
        .unwrap();
    assert_eq!(
        r.status(),
        200,
        "без заголовка версии и ниже минимума — всё равно 200"
    );
}

fn mark_revoked(tx: &rusqlite::Transaction, ctx: &RevokeCtx) -> Result<(), ApiError> {
    tx.execute(
        "INSERT INTO ext_revoked(device_id) VALUES (?1)",
        [ctx.device_id],
    )?;
    Ok(())
}

#[tokio::test]
async fn revoke_device_drops_sessions_and_runs_hooks() {
    const STEPS: &[Migration] = &[Migration {
        name: "001",
        sql: "CREATE TABLE ext_revoked(device_id TEXT);",
    }];
    let srv = TestServer::start_with_modules(|m| {
        m.push(Module {
            name: "ext",
            migrations: STEPS,
            on_device_revoked: Some(mark_revoked),
            ..Module::EMPTY
        })
    })
    .await;
    let s = srv.session("a@x.io", "pc");
    let other = srv.session("a@x.io", "laptop");
    {
        let st = srv.state.clone();
        let mut conn = st.db.lock();
        let tx = conn.transaction().unwrap();
        let ctx = RevokeCtx {
            cipher: &st.cipher,
            user_id: &s.user_id,
            device_id: &s.device_id,
            now_ms: 1,
        };
        mangadl_server::auth::revoke_device(&tx, &st.revoke_hooks, &ctx).unwrap();
        tx.commit().unwrap();
        let n: i64 = conn
            .query_row("SELECT COUNT(*) FROM ext_revoked", [], |r| r.get(0))
            .unwrap();
        assert_eq!(n, 1);
    }
    assert_eq!(srv.client(&s.token).get("/v1/me").await.status(), 401);
    assert_eq!(srv.client(&other.token).get("/v1/me").await.status(), 200);
}

#[test]
fn module_migrations_are_named_and_idempotent() {
    const STEPS: &[Migration] = &[
        Migration {
            name: "001_a",
            sql: "CREATE TABLE ext_a(x INT);",
        },
        Migration {
            name: "002_b",
            sql: "ALTER TABLE ext_a ADD COLUMN y INT;",
        },
    ];
    let mut all = modules();
    all.push(Module {
        name: "ext",
        migrations: STEPS,
        ..Module::EMPTY
    });
    let mut conn = rusqlite::Connection::open_in_memory().unwrap();
    let first = migrate(&mut conn, &all).unwrap();
    assert!(first.contains(&"core/001_init".to_string()));
    assert!(first.contains(&"ext/002_b".to_string()));
    assert!(
        migrate(&mut conn, &all).unwrap().is_empty(),
        "повтор ничего не применяет"
    );
}

#[test]
fn dev_session_cli_needs_mangadl_dev() {
    let dir = tempfile::tempdir().unwrap();
    let db = dir.path().join("t.db");
    let run = |dev: Option<&str>| {
        let mut cmd = std::process::Command::new(env!("CARGO_BIN_EXE_mangadl-server"));
        cmd.args(["admin", "dev-session", "a@x.io", "--device", "sim"])
            .env("MANGADL_DB", &db)
            .env_remove("MANGADL_DEV");
        if let Some(v) = dev {
            cmd.env("MANGADL_DEV", v);
        }
        cmd.output().unwrap()
    };
    let off = run(None);
    assert_eq!(off.status.code(), Some(2));
    assert!(String::from_utf8_lossy(&off.stderr).contains("MANGADL_DEV=1"));
    let on = run(Some("1"));
    assert!(
        on.status.success(),
        "{}",
        String::from_utf8_lossy(&on.stderr)
    );
    assert_eq!(
        String::from_utf8_lossy(&on.stdout).trim().len(),
        64,
        "только токен"
    );
}

#[test]
fn serve_without_env_explains_what_is_missing() {
    let out = std::process::Command::new(env!("CARGO_BIN_EXE_mangadl-server"))
        .arg("serve")
        .env_remove("MANGADL_GOOGLE_CLIENT_ID")
        .env_remove("MANGADL_GOOGLE_CLIENT_IDS")
        .env_remove("MANGADL_TOKEN_KEY")
        .output()
        .unwrap();
    assert_eq!(out.status.code(), Some(2));
    let err = String::from_utf8_lossy(&out.stderr);
    assert!(err.contains("MANGADL_GOOGLE_CLIENT_IDS") && err.contains("MANGADL_TOKEN_KEY"));
}
