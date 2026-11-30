//! Шифрование site_token, мастер-токены, отчёты о сбоях, лимиты.
use mangadl_server::testkit::TestServer;
use mangadl_sync::{Kind, Record};
use serde_json::json;

fn tok(source: &str, token: &str, t: i64) -> Record {
    Record {
        kind: Kind::SiteToken,
        scope: "".into(),
        key: source.into(),
        value: Some(json!({"token": token})),
        updated_at: t,
        device: "D".into(),
    }
}

async fn push(srv: &TestServer, token: &str, recs: Vec<Record>) {
    let r = srv
        .client(token)
        .post("/v1/sync", &json!({"cursor": 0, "push": recs}))
        .await;
    assert_eq!(r.status(), 200);
}

#[tokio::test]
async fn site_token_is_not_stored_in_plain_text() {
    let srv = TestServer::start().await;
    let a = srv.session("a@x.io", "pc");
    push(&srv, &a.token, vec![tok("mangalib", "SECRET-JWT", 1)]).await;
    let blob: Vec<u8> = srv
        .state
        .db
        .lock()
        .query_row(
            "SELECT value FROM records WHERE kind='site_token'",
            [],
            |r| r.get(0),
        )
        .unwrap();
    assert!(!String::from_utf8_lossy(&blob).contains("SECRET-JWT"));
    let b = srv.session("a@x.io", "laptop");
    let got: mangadl_sync::SyncResponse = srv
        .client(&b.token)
        .post("/v1/sync", &json!({"cursor": 0, "push": []}))
        .await
        .json()
        .await
        .unwrap();
    assert_eq!(got.pull[0].value, Some(json!({"token": "SECRET-JWT"})));
}

#[tokio::test]
async fn master_serves_current_donor_token_only_for_allowed_sites() {
    let srv = TestServer::start().await;
    let admin = srv.session("admin@x.io", "pc");
    let r = srv
        .client(&admin.token)
        .put("/v1/me/nick", &json!({"nick": "admin"}))
        .await;
    assert_eq!(r.status(), 200);
    push(
        &srv,
        &admin.token,
        vec![tok("mangalib", "v1", 1), tok("comx", "c", 1)],
    )
    .await;
    {
        let c = srv.state.db.lock();
        mangadl_server::admin::master_set(&c, "mangalib", "admin").unwrap();
        assert!(mangadl_server::admin::master_set(&c, "comx", "admin").is_err());
        assert!(mangadl_server::admin::master_set(&c, "remanga", "nobody").is_err());
    }
    let friend = srv.session("f@x.io", "pc");
    let get = || async {
        srv.client(&friend.token)
            .get("/v1/tokens/master")
            .await
            .json::<serde_json::Value>()
            .await
            .unwrap()
    };
    assert_eq!(get().await, json!({"mangalib": "v1"}));
    push(&srv, &admin.token, vec![tok("mangalib", "v2", 2)]).await;
    assert_eq!(
        get().await,
        json!({"mangalib": "v2"}),
        "перелогин донора обновляет мастер"
    );
    mangadl_server::admin::master_rm(&srv.state.db.lock(), "mangalib").unwrap();
    assert_eq!(get().await, json!({}));
}

#[tokio::test]
async fn reports_are_aggregated_per_day_and_purged() {
    let srv = TestServer::start().await;
    srv.set_now(100 * 86_400_000);
    let a = srv.session("a@x.io", "pc");
    let item = json!({"source_id": "comx", "step": "pages", "kind": "http_5xx",
                      "count": 2, "app_version": "0.3.0"});
    for _ in 0..2 {
        let r = srv
            .client(&a.token)
            .post("/v1/reports", &json!({"items": [item]}))
            .await;
        assert_eq!(r.status(), 204);
    }
    let n: i64 = srv
        .state
        .db
        .lock()
        .query_row("SELECT count FROM reports", [], |r| r.get(0))
        .unwrap();
    assert_eq!(n, 4);
    srv.set_now(131 * 86_400_000);
    mangadl_server::reports::purge(&srv.state.db.lock(), srv.state.now_ms()).unwrap();
    let left: i64 = srv
        .state
        .db
        .lock()
        .query_row("SELECT COUNT(*) FROM reports", [], |r| r.get(0))
        .unwrap();
    assert_eq!(left, 0, "старше 30 дней удаляется");
}

#[tokio::test]
async fn body_over_2mb_rejected() {
    let srv = TestServer::start().await;
    let a = srv.session("a@x.io", "pc");
    let big = "x".repeat(2 * 1024 * 1024 + 1);
    let r = srv
        .client(&a.token)
        .post("/v1/reports", &json!({"items": [], "pad": big}))
        .await;
    assert_eq!(r.status(), 413);
}

#[tokio::test]
async fn rate_per_minute_per_session() {
    let n = mangadl_server::config::DEFAULT_RATE_PER_MIN as usize;
    assert_eq!(n, 300, "D65: лимит на сессию 300 в минуту");
    let srv = TestServer::start().await;
    let a = srv.session("a@x.io", "pc");
    let c = srv.client(&a.token);
    // Бакет пополняется раз в 200 мс: пока шлём 300 запросов, может добавиться
    // пара — поэтому ждём первый 429 не строго на 301-м, а до 2n.
    let mut codes = Vec::new();
    while codes.last() != Some(&429) && codes.len() < 2 * n {
        codes.push(c.get("/v1/me").await.status().as_u16());
    }
    assert!(codes[..n].iter().all(|&s| s == 200), "{codes:?}");
    assert_eq!(codes.last(), Some(&429), "лимит не сработал");
    let b = srv.session("a@x.io", "laptop");
    assert_eq!(
        srv.client(&b.token).get("/v1/me").await.status(),
        200,
        "у другой сессии свой счёт"
    );
}
