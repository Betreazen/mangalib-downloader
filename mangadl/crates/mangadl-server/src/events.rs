//! SSE-канал `GET /v1/events` (спека S3 §5). Только ускоряет доставку: о
//! любом изменении записей пользователя сообщает `records`, клиент сам делает
//! синк. Обрыв ничего не ломает (D16) — обычные триггеры синка остаются.
//!
//! События: `hello {seq}` сразу после подключения, `records {seq, device}` на
//! `Event::RecordsChanged` этого пользователя (кроме своих записей), `resync {}`,
//! если подписчик отстал от broadcast. Heartbeat — комментарий `: ping`.
use std::convert::Infallible;
use std::time::Duration;

use axum::extract::State;
use axum::response::sse::{Event as SseEvent, KeepAlive, Sse};
use axum::routing::get;
use axum::Router;
use futures_util::stream::{self, Stream};
use serde_json::json;
use tokio::sync::broadcast::{error::RecvError, Receiver};

use crate::error::ApiError;
use crate::modules::Module;
use crate::state::{AppState, Event};
use crate::AuthUser;

/// Heartbeat: держат NAT и мобильные сети; Caddy SSE не буферизует.
/// В тестах (фича testkit) интервалы короче, чтобы не ждать минуту.
pub const HEARTBEAT: Duration = if cfg!(feature = "testkit") {
    Duration::from_millis(300)
} else {
    Duration::from_secs(25)
};
/// Как часто поток проверяет, что сессии устройства ещё живы (отзыв).
pub const SESSION_CHECK: Duration = if cfg!(feature = "testkit") {
    Duration::from_millis(300)
} else {
    Duration::from_secs(60)
};

pub const MODULE: Module = Module {
    name: "events",
    routes,
    ..Module::EMPTY
};

fn routes() -> Router<AppState> {
    Router::new().route("/v1/events", get(events))
}

struct Sub {
    st: AppState,
    rx: Receiver<Event>,
    user_id: String,
    device_id: String,
    hello: Option<i64>,
    check: tokio::time::Interval,
}

fn sse(name: &str, data: serde_json::Value) -> SseEvent {
    SseEvent::default().event(name).data(data.to_string())
}

/// Живы ли сессии устройства: отзыв (`auth::revoke_device`) удаляет их все.
async fn alive(st: &AppState, device_id: &str) -> bool {
    let device_id = device_id.to_string();
    let now = st.now_ms();
    st.db
        .call(move |c| {
            Ok(c.query_row(
                "SELECT EXISTS(SELECT 1 FROM sessions WHERE device_id=?1 AND expires_at>?2)",
                (device_id, now),
                |r| r.get::<_, bool>(0),
            )?)
        })
        .await
        .unwrap_or(false)
}

/// Следующее событие потока; `None` — закрыть поток.
async fn next(mut s: Sub) -> Option<(Result<SseEvent, Infallible>, Sub)> {
    if let Some(seq) = s.hello.take() {
        return Some((Ok(sse("hello", json!({ "seq": seq }))), s));
    }
    loop {
        tokio::select! {
            r = s.rx.recv() => match r {
                Ok(Event::RecordsChanged { user_id, seq, device_id })
                    if user_id == s.user_id && device_id != s.device_id =>
                {
                    let ev = sse("records", json!({ "seq": seq, "device": device_id }));
                    return Some((Ok(ev), s));
                }
                Ok(_) => continue,
                Err(RecvError::Lagged(_)) => return Some((Ok(sse("resync", json!({}))), s)),
                Err(RecvError::Closed) => return None,
            },
            _ = s.check.tick() => {
                if !alive(&s.st, &s.device_id).await {
                    return None;
                }
            }
        }
    }
}

async fn events(
    State(st): State<AppState>,
    u: AuthUser,
) -> Result<Sse<impl Stream<Item = Result<SseEvent, Infallible>>>, ApiError> {
    // Подписка до чтения seq: событие между ними придёт, а не потеряется.
    let rx = st.events.subscribe();
    let uid = u.user_id.clone();
    let seq: i64 = st
        .db
        .call(move |c| Ok(c.query_row("SELECT seq FROM users WHERE id=?1", [uid], |r| r.get(0))?))
        .await?;
    let start = tokio::time::Instant::now() + SESSION_CHECK;
    let sub = Sub {
        st,
        rx,
        user_id: u.user_id,
        device_id: u.device_id,
        hello: Some(seq),
        check: tokio::time::interval_at(start, SESSION_CHECK),
    };
    Ok(Sse::new(stream::unfold(sub, next))
        .keep_alive(KeepAlive::new().interval(HEARTBEAT).text("ping")))
}
