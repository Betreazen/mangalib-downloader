//! SSE `/v1/events` (спека S3 §5): hello, фильтр по пользователю и своему
//! устройству, heartbeat, закрытие потока после отзыва устройства.
use std::time::Duration;

use mangadl_server::state::Event;
use mangadl_server::testkit::TestServer;

/// Кадры SSE из ответа: `(event, data)`; комментарий `: ping` → `("ping", "")`.
struct Frames {
    resp: reqwest::Response,
    buf: String,
}

impl Frames {
    /// Следующий кадр; `None` — поток закрыт или 5 с тишины.
    async fn next(&mut self) -> Option<(String, String)> {
        loop {
            if let Some(i) = self.buf.find("\n\n") {
                let frame: String = self.buf.drain(..i + 2).collect();
                let (mut ev, mut data) = (String::new(), String::new());
                for line in frame.lines() {
                    if let Some(v) = line.strip_prefix("event:") {
                        ev = v.trim().into();
                    } else if let Some(v) = line.strip_prefix("data:") {
                        data = v.trim().into();
                    } else if line.starts_with(':') {
                        ev = "ping".into();
                    }
                }
                return Some((ev, data));
            }
            let chunk = tokio::time::timeout(Duration::from_secs(5), self.resp.chunk())
                .await
                .ok()?
                .ok()??;
            self.buf.push_str(&String::from_utf8_lossy(&chunk));
        }
    }

    /// Первый кадр с именем `name`, пропуская прочие.
    async fn until(&mut self, name: &str) -> Option<String> {
        loop {
            let (ev, data) = self.next().await?;
            if ev == name {
                return Some(data);
            }
        }
    }
}

async fn start() -> TestServer {
    TestServer::start().await
}

async fn open(srv: &TestServer, token: &str) -> Frames {
    let resp = srv.client(token).get("/v1/events").await;
    assert_eq!(resp.status(), 200);
    assert_eq!(resp.headers()["content-type"], "text/event-stream");
    Frames {
        resp,
        buf: String::new(),
    }
}

fn changed(user_id: &str, seq: i64, device_id: &str) -> Event {
    Event::RecordsChanged {
        user_id: user_id.into(),
        seq,
        device_id: device_id.into(),
    }
}

#[tokio::test]
async fn hello_then_records_only_from_other_devices_of_same_user() {
    let srv = start().await;
    let pc = srv.session("a@x.io", "pc");
    let phone = srv.session("a@x.io", "phone");
    let other = srv.session("b@x.io", "pc");
    srv.state
        .db
        .lock()
        .execute("UPDATE users SET seq=41 WHERE id=?1", [&pc.user_id])
        .unwrap();

    let mut f = open(&srv, &pc.token).await;
    assert_eq!(f.until("hello").await.unwrap(), r#"{"seq":41}"#);

    let tx = &srv.state.events;
    tx.send(changed(&pc.user_id, 42, &pc.device_id)).unwrap(); // своё эхо — нет
    tx.send(changed(&other.user_id, 43, &other.device_id))
        .unwrap(); // чужой пользователь — нет
    tx.send(changed(&pc.user_id, 44, &phone.device_id)).unwrap();
    let data = f.until("records").await.unwrap();
    let v: serde_json::Value = serde_json::from_str(&data).unwrap();
    assert_eq!(
        v["seq"], 44,
        "первым дошло событие с другого устройства: {data}"
    );
    assert_eq!(v["device"], phone.device_id.as_str());
}

#[tokio::test]
async fn heartbeat_keeps_idle_stream_alive() {
    let srv = start().await;
    let s = srv.session("a@x.io", "pc");
    let mut f = open(&srv, &s.token).await;
    f.until("hello").await.unwrap();
    assert!(f.until("ping").await.is_some(), "heartbeat не пришёл");
}

#[tokio::test]
async fn revoked_device_stream_closes() {
    let srv = start().await;
    let s = srv.session("a@x.io", "pc");
    let mut f = open(&srv, &s.token).await;
    f.until("hello").await.unwrap();
    srv.state
        .db
        .lock()
        .execute("DELETE FROM sessions WHERE device_id=?1", [&s.device_id])
        .unwrap();
    // Пинги до проверки сессии допустимы; потом поток закрывается.
    let mut frames = 0;
    while f.next().await.is_some() {
        frames += 1;
        assert!(frames < 20, "поток не закрылся после отзыва");
    }
}

#[tokio::test]
async fn events_need_session() {
    let srv = start().await;
    let r = srv.client("bad").get("/v1/events").await;
    assert_eq!(r.status(), 401);
}
