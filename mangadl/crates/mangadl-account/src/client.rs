//! HTTP-клиент API v1 (спека §6). Один `sync` — цикл запросов, пока есть
//! outbox или `more`. HTTP через `mangadl_core::http::client_builder()`:
//! на Android у него свой TLS-конфиг.
use std::collections::BTreeMap;
use std::time::Duration;

use mangadl_sync::{
    Alias, AuthResponse, DeviceInfo, ErrorBody, GoogleAuthRequest, Kind, Me, NickAvailability,
    NickRequest, ReportItem, ReportsRequest, SyncRequest, SyncResponse, PUSH_LIMIT, VERSION_HEADER,
};
use serde::de::DeserializeOwned;

use crate::{Account, AccountError};

/// Расхождение часов больше этого — поправка к updated_at (спека §14).
const CLOCK_TOLERANCE_MS: i64 = 2 * 60 * 1000;
const TIMEOUT: Duration = Duration::from_secs(30);

pub struct SyncClient {
    // pub(crate): приёмнику SSE (events.rs, S3) нужен свой HTTP-клиент без
    // общего таймаута, но с тем же адресом, сессией и версией.
    pub(crate) base: String,
    pub(crate) session: String,
    pub(crate) version: String,
    http: reqwest::Client,
}

#[derive(Debug, Default)]
pub struct SyncOutcome {
    pub pushed: usize,
    pub pulled: usize,
    pub aliases: Vec<Alias>,
    /// Ник сменился на сервере (другое устройство сделало set_nick).
    pub nick_changed: Option<String>,
}

/// Текст с цепочкой причин: `to_string()` reqwest даёт лишь «error sending
/// request», а настоящая причина (TLS, DNS, отказ соединения) — в `source()`.
fn http_err(e: reqwest::Error) -> AccountError {
    let mut text = e.to_string();
    let mut src = std::error::Error::source(&e);
    while let Some(cause) = src {
        text.push_str(": ");
        text.push_str(&cause.to_string());
        src = cause.source();
    }
    AccountError::Http(text)
}

fn http_client() -> Result<reqwest::Client, AccountError> {
    mangadl_core::http::client_builder()
        .timeout(TIMEOUT)
        .build()
        .map_err(http_err)
}

async fn parse<T: DeserializeOwned>(resp: reqwest::Response) -> Result<T, AccountError> {
    let status = resp.status().as_u16();
    if resp.status().is_success() {
        return resp.json().await.map_err(http_err);
    }
    let body: ErrorBody = resp.json().await.unwrap_or(ErrorBody {
        error: "http".into(),
        message: format!("сервер ответил {status}"),
    });
    Err(AccountError::Server {
        status,
        code: body.error,
        message: body.message,
    })
}

async fn expect_ok(resp: reqwest::Response) -> Result<(), AccountError> {
    if resp.status().is_success() {
        return Ok(());
    }
    parse::<serde_json::Value>(resp).await.map(|_| ())
}

/// Обмен id_token Google на сессию сервера (спека §7.4).
pub async fn login_google(
    base: &str,
    version: &str,
    id_token: &str,
    device: DeviceInfo,
    nonce: Option<&str>,
) -> Result<AuthResponse, AccountError> {
    let body = GoogleAuthRequest {
        id_token: id_token.into(),
        device,
        nonce: nonce.map(String::from),
    };
    let resp = http_client()?
        .post(format!("{}/v1/auth/google", base.trim_end_matches('/')))
        .header(VERSION_HEADER, version)
        .json(&body)
        .send()
        .await
        .map_err(http_err)?;
    parse(resp).await
}

impl SyncClient {
    pub fn new(base: &str, session: &str, version: &str) -> SyncClient {
        SyncClient {
            base: base.trim_end_matches('/').into(),
            session: session.into(),
            version: version.into(),
            http: http_client().unwrap_or_default(),
        }
    }

    fn req(&self, m: reqwest::Method, path: &str) -> reqwest::RequestBuilder {
        self.http
            .request(m, format!("{}{}", self.base, path))
            .bearer_auth(&self.session)
            .header(VERSION_HEADER, &self.version)
    }

    /// Часы сервера по заголовку Date: расхождение больше 2 мин — поправка.
    fn note_clock(&self, acc: &Account, resp: &reqwest::Response) {
        let server = resp
            .headers()
            .get(reqwest::header::DATE)
            .and_then(|v| v.to_str().ok())
            .and_then(|s| chrono::DateTime::parse_from_rfc2822(s).ok())
            .map(|d| d.timestamp_millis());
        let Some(server) = server else { return };
        let diff = server - chrono::Utc::now().timestamp_millis();
        let offset = if diff.abs() > CLOCK_TOLERANCE_MS {
            diff
        } else {
            0
        };
        if offset != 0 {
            tracing::warn!(offset_ms = offset, "часы устройства расходятся с сервером");
        }
        acc.set_clock_offset(offset);
    }

    /// Полный синк: отправить outbox, принять чужое, применить алиасы.
    pub async fn sync(&self, acc: &Account) -> Result<SyncOutcome, AccountError> {
        let mut out = SyncOutcome::default();
        loop {
            let cursor: i64 = acc
                .meta_get("cursor")?
                .and_then(|s| s.parse().ok())
                .unwrap_or(0);
            let push = acc.take_outbox(PUSH_LIMIT)?;
            let body = SyncRequest {
                cursor,
                push: push.clone(),
            };
            let resp = self
                .req(reqwest::Method::POST, "/v1/sync")
                .json(&body)
                .send()
                .await
                .map_err(http_err)?;
            self.note_clock(acc, &resp);
            let r: SyncResponse = parse(resp).await?;
            acc.ack_outbox(&push)?;
            acc.apply_aliases(&r.aliases)?;
            for rec in &r.pull {
                // Вход сайта с ротирующейся сессией — только свой, чужой не берём.
                if rec.kind == Kind::SiteToken && mangadl_core::session_jar::device_local(&rec.key)
                {
                    continue;
                }
                acc.merge_in(rec, false)?;
            }
            acc.meta_set("cursor", &r.cursor.to_string())?;
            if let Some(n) = &r.nick {
                if acc.meta_get("nick")?.as_deref() != Some(n.as_str()) {
                    acc.meta_set("nick", n)?;
                    out.nick_changed = Some(n.clone());
                }
            }
            out.pushed += push.len();
            out.pulled += r.pull.len();
            // Склейка переносит записи на новый uid и кладёт их в outbox —
            // ещё один проход отправит их сразу, а не через 2 минуты.
            let glued = !r.aliases.is_empty();
            out.aliases.extend(r.aliases);
            if !r.more && !glued && push.len() < PUSH_LIMIT {
                break;
            }
        }
        let now = chrono::Utc::now().timestamp_millis();
        acc.meta_set("last_sync", &now.to_string())?;
        Ok(out)
    }

    /// Последний синк перед выходом/обновлением (S4): только если есть что отправить.
    pub async fn flush(&self, acc: &Account) -> Result<bool, AccountError> {
        if acc.pending()? == 0 {
            return Ok(false);
        }
        self.sync(acc).await.map(|_| true)
    }

    pub async fn fetch_master(&self, acc: &Account) -> Result<(), AccountError> {
        let resp = self
            .req(reqwest::Method::GET, "/v1/tokens/master")
            .send()
            .await
            .map_err(http_err)?;
        let m: BTreeMap<String, String> = parse(resp).await?;
        acc.set_master(&m)
    }

    pub async fn send_reports(&self, items: &[ReportItem]) -> Result<(), AccountError> {
        if items.is_empty() {
            return Ok(());
        }
        let body = ReportsRequest {
            items: items.to_vec(),
        };
        let resp = self
            .req(reqwest::Method::POST, "/v1/reports")
            .json(&body)
            .send()
            .await
            .map_err(http_err)?;
        expect_ok(resp).await
    }

    pub async fn me(&self) -> Result<Me, AccountError> {
        let resp = self
            .req(reqwest::Method::GET, "/v1/me")
            .send()
            .await
            .map_err(http_err)?;
        parse(resp).await
    }

    /// Свободен ли ник (онбординг, проверка на лету).
    pub async fn nick_available(&self, nick: &str) -> Result<NickAvailability, AccountError> {
        let resp = self
            .req(reqwest::Method::GET, "/v1/nick/available")
            .query(&[("nick", nick)])
            .send()
            .await
            .map_err(http_err)?;
        parse(resp).await
    }

    pub async fn set_nick(&self, nick: &str) -> Result<String, AccountError> {
        let resp = self
            .req(reqwest::Method::PUT, "/v1/me/nick")
            .json(&NickRequest { nick: nick.into() })
            .send()
            .await
            .map_err(http_err)?;
        let r: NickRequest = parse(resp).await?;
        Ok(r.nick)
    }

    pub async fn logout(&self) -> Result<(), AccountError> {
        let resp = self
            .req(reqwest::Method::POST, "/v1/auth/logout")
            .send()
            .await
            .map_err(http_err)?;
        expect_ok(resp).await
    }

    /// Мои устройства (S4 §5).
    pub async fn devices(&self) -> Result<Vec<mangadl_sync::DeviceRow>, AccountError> {
        let resp = self
            .req(reqwest::Method::GET, "/v1/devices")
            .send()
            .await
            .map_err(http_err)?;
        parse(resp).await
    }

    /// «Выйти на нём» для другого устройства (S4 §5).
    pub async fn revoke_device(&self, id: &str) -> Result<(), AccountError> {
        let resp = self
            .req(reqwest::Method::DELETE, &format!("/v1/devices/{id}"))
            .send()
            .await
            .map_err(http_err)?;
        expect_ok(resp).await
    }
}
