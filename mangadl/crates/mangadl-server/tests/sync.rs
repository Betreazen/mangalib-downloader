//! Синк: LWW, seq, курсор, страницы, «нет эха», прижатие времени, запись от сервера.
use mangadl_server::state::Event;
use mangadl_server::testkit::{TestClient, TestServer};
use mangadl_sync::{Kind, Record, SyncResponse};
use serde_json::json;

fn r(kind: Kind, scope: &str, key: &str, v: serde_json::Value, t: i64, dev: &str) -> Record {
    Record {
        kind,
        scope: scope.into(),
        key: key.into(),
        value: Some(v),
        updated_at: t,
        device: dev.into(),
    }
}

async fn sync(c: &TestClient, cursor: i64, push: Vec<Record>) -> SyncResponse {
    let resp = c
        .post("/v1/sync", &json!({"cursor": cursor, "push": push}))
        .await;
    assert_eq!(resp.status(), 200);
    resp.json().await.unwrap()
}

#[tokio::test]
async fn push_then_other_device_pulls_without_echo() {
    let srv = TestServer::start().await;
    let a = srv.session("a@x.io", "pc");
    let b = srv.session("a@x.io", "laptop");
    let (ca, cb) = (srv.client(&a.token), srv.client(&b.token));
    let push = vec![r(Kind::Tracked, "u1", "", json!(true), 10, "A")];
    let ra = sync(&ca, 0, push.clone()).await;
    assert!(ra.pull.is_empty(), "свои записи не возвращаются");
    assert_eq!(ra.cursor, 1);
    let rb = sync(&cb, 0, vec![]).await;
    assert_eq!(rb.pull, push);
    assert!(sync(&cb, rb.cursor, vec![]).await.pull.is_empty());
}

#[tokio::test]
async fn losing_push_does_not_bump_seq() {
    let srv = TestServer::start().await;
    let a = srv.session("a@x.io", "pc");
    let ca = srv.client(&a.token);
    sync(
        &ca,
        0,
        vec![r(Kind::Tracked, "u1", "", json!(true), 20, "B")],
    )
    .await;
    let resp = sync(
        &ca,
        1,
        vec![r(Kind::Tracked, "u1", "", json!(false), 10, "A")],
    )
    .await;
    assert_eq!(resp.cursor, 1, "проигравшая запись не меняет хранимое");
}

#[tokio::test]
async fn pull_pages_with_more() {
    let srv = TestServer::start().await;
    let a = srv.session("a@x.io", "pc");
    let b = srv.session("a@x.io", "laptop");
    let ca = srv.client(&a.token);
    for chunk in 0..5 {
        let push: Vec<Record> = (0..500)
            .map(|i| r(Kind::Read, "u1", &format!("{chunk}-{i}"), json!({}), 1, "A"))
            .collect();
        sync(&ca, 0, push).await;
    }
    let cb = srv.client(&b.token);
    let (mut cursor, mut total, mut pages) = (0, 0, 0);
    loop {
        let resp = sync(&cb, cursor, vec![]).await;
        total += resp.pull.len();
        pages += 1;
        cursor = resp.cursor;
        if !resp.more {
            break;
        }
    }
    assert_eq!((total, pages), (2500, 2));
}

#[tokio::test]
async fn too_big_push_rejected_and_future_clamped() {
    let srv = TestServer::start().await;
    srv.set_now(1_000_000);
    let a = srv.session("a@x.io", "pc");
    let ca = srv.client(&a.token);
    let push: Vec<Record> = (0..501)
        .map(|i| r(Kind::Read, "u", &i.to_string(), json!({}), 1, "A"))
        .collect();
    let resp = ca
        .post("/v1/sync", &json!({"cursor": 0, "push": push}))
        .await;
    assert_eq!(resp.status(), 413);
    sync(
        &ca,
        0,
        vec![r(Kind::Tracked, "u1", "", json!(true), 9_000_000_000, "A")],
    )
    .await;
    let b = srv.session("a@x.io", "laptop");
    let got = sync(&srv.client(&b.token), 0, vec![]).await;
    assert_eq!(got.pull[0].updated_at, 1_000_000);
}

#[tokio::test]
async fn users_are_isolated_and_event_is_sent() {
    let srv = TestServer::start().await;
    let mut rx = srv.state.events.subscribe();
    let a = srv.session("a@x.io", "pc");
    let b = srv.session("b@x.io", "pc");
    sync(
        &srv.client(&a.token),
        0,
        vec![r(Kind::Tracked, "u1", "", json!(true), 10, "A")],
    )
    .await;
    assert!(sync(&srv.client(&b.token), 0, vec![]).await.pull.is_empty());
    let ev = rx.try_recv().unwrap();
    assert_eq!(
        ev,
        Event::RecordsChanged {
            user_id: a.user_id,
            seq: 1,
            device_id: a.device_id
        }
    );
}

#[tokio::test]
async fn client_cannot_push_tracker_but_server_can() {
    let srv = TestServer::start().await;
    let a = srv.session("a@x.io", "pc");
    let ca = srv.client(&a.token);
    let resp = sync(
        &ca,
        0,
        vec![r(Kind::Tracker, "u1", "mangalib", json!({"n": 1}), 10, "A")],
    )
    .await;
    assert_eq!(resp.cursor, 0, "клиентский tracker отброшен");
    let mut rx = srv.state.events.subscribe();
    let rec = r(
        Kind::Tracker,
        "u1",
        "mangalib",
        json!({"n": 2}),
        20,
        "ignored",
    );
    let seq = mangadl_server::sync::store::write_as_server(&srv.state, &a.user_id, vec![rec])
        .await
        .unwrap();
    assert_eq!(seq, Some(1));
    match rx.try_recv().unwrap() {
        Event::RecordsChanged { device_id, .. } => assert_eq!(device_id, "server"),
    }
    let got = sync(&ca, 0, vec![]).await;
    assert_eq!(got.pull.len(), 1);
    assert_eq!(got.pull[0].device, "server");
}
