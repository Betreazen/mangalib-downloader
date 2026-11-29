//! Приёмник SSE против настоящего сервера (testkit S1): событие другого
//! устройства → Signal::Remote; плохая сессия → SignedOut и выход.
use std::time::Duration;

use mangadl_account::client::SyncClient;
use mangadl_account::events::{listen, Signal};
use mangadl_server::state::Event;
use mangadl_server::testkit::TestServer;

#[tokio::test]
async fn remote_change_signals_sync() {
    let srv = TestServer::start().await;
    let pc = srv.session("a@x.io", "pc");
    let phone = srv.session("a@x.io", "phone");
    let client = SyncClient::new(&srv.base, &pc.token, "99.0.0");
    let (tx, mut rx) = tokio::sync::mpsc::unbounded_channel();
    let task = tokio::spawn(async move {
        listen(
            &client,
            || 0,
            move |s| {
                let _ = tx.send(s);
            },
        )
        .await
    });
    // Подписка поднимается асинхронно: шлём событие, пока не дойдёт.
    let got = tokio::time::timeout(Duration::from_secs(10), async {
        loop {
            let _ = srv.state.events.send(Event::RecordsChanged {
                user_id: pc.user_id.clone(),
                seq: 7,
                device_id: phone.device_id.clone(),
            });
            if let Ok(Some(s)) = tokio::time::timeout(Duration::from_millis(200), rx.recv()).await {
                return s;
            }
        }
    })
    .await
    .expect("сигнал не пришёл");
    assert_eq!(got, Signal::Remote);
    task.abort();
}

#[tokio::test]
async fn bad_session_stops_with_signed_out() {
    let srv = TestServer::start().await;
    let client = SyncClient::new(&srv.base, "bad", "99.0.0");
    let stop = tokio::time::timeout(Duration::from_secs(10), listen(&client, || 0, |_| {}))
        .await
        .expect("listen не остановился");
    assert_eq!(stop, Signal::SignedOut);
}

#[tokio::test]
async fn tracker_status_covers_only_ok_sites() {
    use mangadl_account::tracker_hints::fetch_status;
    let srv = TestServer::start().await;
    let s = srv.session("a@x.io", "pc");
    srv.state
        .db
        .lock()
        .execute_batch(
            "INSERT INTO tracker_sites(source_id, state) VALUES ('mangalib','ok'), ('comx','down'), ('newmanga','client');",
        )
        .unwrap();
    let st = fetch_status(&SyncClient::new(&srv.base, &s.token, "99.0.0"))
        .await
        .unwrap();
    assert_eq!(st.covered(), ["mangalib".to_string()].into_iter().collect());
    assert!(fetch_status(&SyncClient::new(&srv.base, "bad", "99.0.0"))
        .await
        .is_err());
}
