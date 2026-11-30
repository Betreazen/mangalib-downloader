//! Синк-клиент против in-process сервера (testkit).
use mangadl_account::{client::SyncClient, Account, AccountError};
use mangadl_server::testkit::TestServer;
use mangadl_sync::Kind;
use serde_json::json;

#[tokio::test]
async fn two_accounts_exchange_through_server() {
    let srv = TestServer::start().await;
    let (sa, sb) = (srv.session("a@x.io", "A"), srv.session("a@x.io", "B"));
    let (ta, tb) = (tempfile::tempdir().unwrap(), tempfile::tempdir().unwrap());
    let a = Account::open(ta.path(), &sa.device_id).unwrap();
    let b = Account::open(tb.path(), &sb.device_id).unwrap();
    let ca = SyncClient::new(&srv.base, &sa.token, "99.0.0");
    let cb = SyncClient::new(&srv.base, &sb.token, "99.0.0");
    a.put_local(Kind::Tracked, "u1", "", Some(json!(true)))
        .unwrap();
    assert_eq!(ca.sync(&a).await.unwrap().pushed, 1);
    assert_eq!(a.pending().unwrap(), 0);
    assert_eq!(cb.sync(&b).await.unwrap().pulled, 1);
    let got = b.get(Kind::Tracked, "u1", "").unwrap().unwrap();
    assert_eq!(got.value, Some(json!(true)));
    assert!(b.meta_get("last_sync").unwrap().is_some());
}

#[tokio::test]
async fn upgrade_and_unauthorized_are_typed_errors() {
    let srv = TestServer::start_with(|c| c.min_client = "2.0.0".into()).await;
    let s = srv.session("a@x.io", "A");
    let t = tempfile::tempdir().unwrap();
    let a = Account::open(t.path(), &s.device_id).unwrap();
    let e = SyncClient::new(&srv.base, &s.token, "1.0.0")
        .sync(&a)
        .await
        .unwrap_err();
    assert!(
        matches!(e, AccountError::Server { status: 426, .. }),
        "{e:?}"
    );
    let e = SyncClient::new(&srv.base, "bad", "2.0.0")
        .sync(&a)
        .await
        .unwrap_err();
    assert!(
        matches!(e, AccountError::Server { status: 401, .. }),
        "{e:?}"
    );
}

#[tokio::test]
async fn flush_sends_only_when_pending() {
    let srv = TestServer::start().await;
    let s = srv.session("a@x.io", "A");
    let t = tempfile::tempdir().unwrap();
    let a = Account::open(t.path(), &s.device_id).unwrap();
    let c = SyncClient::new(&srv.base, &s.token, "99.0.0");
    assert!(!c.flush(&a).await.unwrap());
    a.put_local(Kind::Tracked, "u1", "", Some(json!(true)))
        .unwrap();
    assert!(c.flush(&a).await.unwrap());
    assert_eq!(a.pending().unwrap(), 0);
}

#[tokio::test]
async fn offline_keeps_outbox() {
    let t = tempfile::tempdir().unwrap();
    let a = Account::open(t.path(), "d").unwrap();
    a.put_local(Kind::Tracked, "u1", "", Some(json!(true)))
        .unwrap();
    let e = SyncClient::new("http://127.0.0.1:9", "x", "1")
        .sync(&a)
        .await
        .unwrap_err();
    assert!(matches!(e, AccountError::Http(_)), "{e:?}");
    assert_eq!(a.pending().unwrap(), 1);
}

#[tokio::test]
async fn master_tokens_and_nick_through_client() {
    let srv = TestServer::start().await;
    let s = srv.session("a@x.io", "A");
    let t = tempfile::tempdir().unwrap();
    let a = Account::open(t.path(), &s.device_id).unwrap();
    let c = SyncClient::new(&srv.base, &s.token, "99.0.0");
    assert_eq!(c.set_nick("Луффи").await.unwrap(), "Луффи");
    a.save_site_token("mangalib", "JWT").unwrap();
    c.sync(&a).await.unwrap();
    mangadl_server::admin::master_set(&srv.state.db.lock(), "mangalib", "луффи").unwrap();
    let t2 = tempfile::tempdir().unwrap();
    let s2 = srv.session("friend@x.io", "F");
    let f = Account::open(t2.path(), &s2.device_id).unwrap();
    SyncClient::new(&srv.base, &s2.token, "99.0.0")
        .fetch_master(&f)
        .await
        .unwrap();
    assert_eq!(f.effective_tokens().unwrap()["mangalib"], "JWT");
    assert_eq!(c.me().await.unwrap().nick.as_deref(), Some("Луффи"));
    c.logout().await.unwrap();
    assert!(c.me().await.is_err());
}

#[tokio::test]
async fn nick_set_on_one_device_reaches_the_other_by_sync() {
    let srv = TestServer::start().await;
    let (sa, sb) = (srv.session("a@x.io", "A"), srv.session("a@x.io", "B"));
    let (ta, tb) = (tempfile::tempdir().unwrap(), tempfile::tempdir().unwrap());
    let a = Account::open(ta.path(), &sa.device_id).unwrap();
    let b = Account::open(tb.path(), &sb.device_id).unwrap();
    let ca = SyncClient::new(&srv.base, &sa.token, "99.0.0");
    let cb = SyncClient::new(&srv.base, &sb.token, "99.0.0");
    assert_eq!(
        cb.sync(&b).await.unwrap().nick_changed,
        None,
        "ника ещё нет"
    );
    ca.set_nick("Луффи").await.unwrap();
    let out = cb.sync(&b).await.unwrap();
    assert_eq!(out.nick_changed.as_deref(), Some("Луффи"));
    assert_eq!(b.meta_get("nick").unwrap().as_deref(), Some("Луффи"));
    assert_eq!(
        cb.sync(&b).await.unwrap().nick_changed,
        None,
        "повтор — без события"
    );
    ca.set_nick("Зоро").await.unwrap();
    assert_eq!(
        cb.sync(&b).await.unwrap().nick_changed.as_deref(),
        Some("Зоро")
    );
    let _ = a;
}
