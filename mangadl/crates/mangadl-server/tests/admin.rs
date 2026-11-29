//! CLI-админка и бэкап (спека §12).
use mangadl_server::{admin, crypto::TokenCipher, db::migrate, db::Db, modules::modules};

fn db() -> Db {
    let db = Db::open_in_memory().unwrap();
    migrate(&mut db.lock(), &modules()).unwrap();
    db
}

#[test]
fn revoke_and_delete_user() {
    let db = db();
    let mut c = db.lock();
    let s = admin::dev_session(&c, "a@x.io", "pc", 1).unwrap();
    admin::dev_session(&c, "a@x.io", "laptop", 1).unwrap();
    c.execute("UPDATE users SET nick='Луффи', nick_lower='луффи'", [])
        .unwrap();
    assert_eq!(admin::users(&c).unwrap()[0].devices, 2);
    let cipher = TokenCipher::new([0; 32]);
    admin::revoke(&mut c, &cipher, &s.device_id, 2).unwrap();
    let sessions = |c: &rusqlite::Connection| -> i64 {
        c.query_row("SELECT COUNT(*) FROM sessions", [], |r| r.get(0))
            .unwrap()
    };
    assert_eq!(sessions(&c), 1);
    assert_eq!(admin::revoke_user(&mut c, &cipher, "ЛУФФИ", 3).unwrap(), 2);
    assert_eq!(sessions(&c), 0);
    assert!(admin::revoke(&mut c, &cipher, "нет-такого", 4).is_err());
    admin::delete_user(&c, "луффи").unwrap();
    assert!(admin::users(&c).unwrap().is_empty());
}

#[test]
fn min_client_and_health() {
    let db = db();
    let c = db.lock();
    admin::set_min_client(&c, "0.5.0").unwrap();
    assert_eq!(mangadl_server::core::min_client(&c, "0.0.0"), "0.5.0");
    let s = admin::dev_session(&c, "a@x.io", "pc", 1).unwrap();
    let day = mangadl_server::reports::day(10 * 86_400_000);
    c.execute(
        "INSERT INTO reports VALUES (?1, ?2, '0.3.0', 'comx', 'pages', 'http_5xx', 7)",
        (&s.user_id, day),
    )
    .unwrap();
    let rows = admin::health(&c, 1, 10 * 86_400_000).unwrap();
    assert_eq!(
        rows,
        vec![("comx".into(), "pages".into(), "http_5xx".into(), 7)]
    );
}

#[test]
fn backup_rotates() {
    let db = db();
    let dir = tempfile::tempdir().unwrap();
    let base = chrono::Utc::now();
    for i in 0..4 {
        admin::backup(
            &db.lock(),
            dir.path(),
            2,
            base + chrono::Duration::seconds(i),
        )
        .unwrap();
    }
    assert_eq!(std::fs::read_dir(dir.path()).unwrap().count(), 2);
}

#[test]
fn gen_key_is_valid() {
    assert!(mangadl_server::config::decode_key(&admin::gen_key()).is_some());
}

#[test]
fn backup_cli_writes_snapshot() {
    let dir = tempfile::tempdir().unwrap();
    let out = std::process::Command::new(env!("CARGO_BIN_EXE_mangadl-server"))
        .args(["backup"])
        .arg(dir.path().join("bk"))
        .args(["--keep", "3"])
        .env("MANGADL_DB", dir.path().join("t.db"))
        .output()
        .unwrap();
    assert!(
        out.status.success(),
        "{}",
        String::from_utf8_lossy(&out.stderr)
    );
    assert_eq!(std::fs::read_dir(dir.path().join("bk")).unwrap().count(), 1);
}
