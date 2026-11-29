//! Приёмник SSE `/v1/events` (спека S3 §6.1). Только ускоряет синк: на
//! `records`/`resync` (и на `hello`, если сервер ушёл вперёд курсора) зовёт
//! `on(Signal::Remote)`, синк делает вызывающий. Обрыв — переподключение с
//! паузой 1, 2, 4… 30 с (±20 %); обычные триггеры синка работают и без SSE (D16).
use std::time::Duration;

use mangadl_sync::VERSION_HEADER;

use crate::client::SyncClient;

/// Что сообщить вызывающему.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Signal {
    /// На сервере новые записи — пора синкнуться.
    Remote,
    /// 401: сессия недействительна, слушать дальше незачем.
    SignedOut,
    /// 426: клиент устарел (обновление — забота updater S4).
    UpgradeRequired,
}

/// Heartbeat сервера — 25 с: тишина дольше минуты = мёртвое соединение.
const READ_TIMEOUT: Duration = Duration::from_secs(60);
const CONNECT_TIMEOUT: Duration = Duration::from_secs(15);
const BACKOFF_MAX: Duration = Duration::from_secs(30);

/// Вынуть из буфера готовые кадры `(event, data)`. Комментарии (`: ping`)
/// событий не дают; незаконченный хвост остаётся в буфере.
pub fn take_frames(buf: &mut String) -> Vec<(String, String)> {
    let mut out = Vec::new();
    while let Some(i) = buf.find("\n\n") {
        let frame: String = buf.drain(..i + 2).collect();
        let (mut ev, mut data) = (String::new(), String::new());
        for line in frame.lines() {
            if let Some(v) = line.strip_prefix("event:") {
                ev = v.trim().into();
            } else if let Some(v) = line.strip_prefix("data:") {
                data = v.trim().into();
            }
        }
        if !ev.is_empty() {
            out.push((ev, data));
        }
    }
    out
}

/// Нужен ли синк по кадру: `records`/`resync` — да; `hello` — если seq
/// сервера больше локального курсора (пока были оффлайн, что-то пришло).
pub fn wants_sync(event: &str, data: &str, cursor: i64) -> bool {
    match event {
        "records" | "resync" => true,
        "hello" => serde_json::from_str::<serde_json::Value>(data)
            .ok()
            .and_then(|v| v["seq"].as_i64())
            .is_some_and(|seq| seq > cursor),
        _ => false,
    }
}

/// Пауза перед переподключением № `attempt` (с нуля): 1, 2, 4… до 30 с,
/// разброс `u ∈ [0, 1)` даёт ±20 %, чтобы клиенты не ломились разом.
pub fn backoff(attempt: u32, u: f64) -> Duration {
    let base = Duration::from_secs(1u64 << attempt.min(5)).min(BACKOFF_MAX);
    base.mul_f64(0.8 + 0.4 * u.clamp(0.0, 1.0))
}

enum End {
    /// Поток был и закрылся (или оборвался) — переподключиться сразу с нуля.
    Dropped,
    /// Не подключились — пауза растёт.
    Failed,
    Stop(Signal),
}

async fn once(
    http: &reqwest::Client,
    c: &SyncClient,
    cursor: &(impl Fn() -> i64 + Sync),
    on: &(impl Fn(Signal) + Sync),
) -> End {
    let resp = http
        .get(format!("{}/v1/events", c.base))
        .bearer_auth(&c.session)
        .header(VERSION_HEADER, &c.version)
        .send()
        .await;
    let mut resp = match resp {
        Ok(r) => r,
        Err(e) => {
            tracing::debug!(error = %e, "SSE: нет соединения");
            return End::Failed;
        }
    };
    match resp.status().as_u16() {
        200 => {}
        401 => return End::Stop(Signal::SignedOut),
        426 => return End::Stop(Signal::UpgradeRequired),
        s => {
            tracing::debug!(status = s, "SSE: сервер не принял подписку");
            return End::Failed;
        }
    }
    let mut buf = String::new();
    while let Ok(Some(chunk)) = resp.chunk().await {
        buf.push_str(&String::from_utf8_lossy(&chunk));
        for (ev, data) in take_frames(&mut buf) {
            if wants_sync(&ev, &data, cursor()) {
                on(Signal::Remote);
            }
        }
    }
    End::Dropped
}

/// Слушать события сервера, пока сессия жива. Возвращает причину остановки
/// (`SignedOut`/`UpgradeRequired`); её же передаёт в `on`. `cursor` — текущий
/// курсор синка аккаунта (для `hello`).
pub async fn listen(
    c: &SyncClient,
    cursor: impl Fn() -> i64 + Sync,
    on: impl Fn(Signal) + Sync,
) -> Signal {
    // Свой клиент: у SyncClient общий таймаут 30 с, он рвал бы поток.
    let http = mangadl_core::http::client_builder()
        .connect_timeout(CONNECT_TIMEOUT)
        .read_timeout(READ_TIMEOUT)
        .build()
        .unwrap_or_default();
    let mut attempt = 0u32;
    loop {
        match once(&http, c, &cursor, &on).await {
            End::Stop(s) => {
                on(s);
                return s;
            }
            End::Dropped => attempt = 0,
            End::Failed => attempt += 1,
        }
        // ponytail: псевдослучайность из часов — криптостойкость не нужна.
        let u = f64::from(chrono::Utc::now().timestamp_subsec_nanos() % 1000) / 1000.0;
        tokio::time::sleep(backoff(attempt, u)).await;
    }
}

/// Текущий курсор синка аккаунта (для `listen`).
pub fn cursor_of(acc: &crate::Account) -> i64 {
    acc.meta_get("cursor")
        .ok()
        .flatten()
        .and_then(|s| s.parse().ok())
        .unwrap_or(0)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn frames_split_skip_comments_and_keep_tail() {
        let mut buf = String::from(
            "event: hello\ndata: {\"seq\":3}\n\n: ping\n\nevent: records\ndata: {\"seq\":4}\n\nevent: res",
        );
        let f = take_frames(&mut buf);
        assert_eq!(
            f,
            vec![
                ("hello".into(), r#"{"seq":3}"#.into()),
                ("records".into(), r#"{"seq":4}"#.into())
            ]
        );
        assert_eq!(
            buf, "event: res",
            "незаконченный кадр ждёт следующего куска"
        );
    }

    #[test]
    fn hello_wants_sync_only_when_server_is_ahead() {
        assert!(wants_sync("hello", r#"{"seq":5}"#, 4));
        assert!(!wants_sync("hello", r#"{"seq":4}"#, 4));
        assert!(wants_sync("records", r#"{"seq":1,"device":"x"}"#, 99));
        assert!(wants_sync("resync", "{}", 0));
        assert!(!wants_sync("ping", "", 0));
    }

    #[test]
    fn backoff_doubles_to_thirty_seconds_with_jitter() {
        assert_eq!(backoff(0, 0.5), Duration::from_secs(1));
        assert_eq!(backoff(3, 0.5), Duration::from_secs(8));
        assert_eq!(backoff(9, 0.5), Duration::from_secs(30));
        assert_eq!(backoff(9, 0.0), Duration::from_secs(24));
        assert!(backoff(9, 0.999) < Duration::from_secs(36));
    }
}
