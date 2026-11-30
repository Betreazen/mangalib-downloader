//! Адаптеры источников — модуль на сайт (liblib = всё *Lib-семейство).

pub mod comx;
pub mod inkstory;
pub mod liblib;
pub mod mangabuff;
pub mod mangadex;
pub mod mangahub;
pub mod mangapoisk;
pub mod mock;
pub mod readmanga;
pub mod remanga;
pub mod senkuro;
pub mod webtoons;

use std::collections::HashMap;
use std::time::Duration;

use serde_json::Value;

use crate::config;

/// Заголовок `Referer: <base_url>/` для CDN картинок (хотлинк-защита).
pub(crate) fn referer_headers(base_url: &str) -> HashMap<String, String> {
    HashMap::from([("Referer".to_string(), format!("{base_url}/"))])
}

/// Python `str(value)` для `x.get(k, "")`: отсутствие ключа -> "",
/// null -> "None" (да, как str(None)) — «грязные данные» не меняют поведение.
pub(crate) fn py_str(v: Option<&Value>) -> String {
    match v {
        None => String::new(),
        Some(Value::Null) => "None".into(),
        Some(Value::String(s)) => s.clone(),
        Some(other) => other.to_string(),
    }
}

/// Python `str(x or "")`: null/0/""/отсутствие -> "", число -> его строка.
pub(crate) fn py_str_or_empty(v: Option<&Value>) -> String {
    match v {
        None | Some(Value::Null) => String::new(),
        Some(Value::String(s)) => s.clone(),
        Some(Value::Number(n)) if n.as_f64() == Some(0.0) => String::new(),
        Some(other) => other.to_string(),
    }
}

/// Python `value or ""` для строковых полей: null/""/отсутствие -> "".
pub(crate) fn str_or_empty(v: Option<&Value>) -> String {
    v.and_then(Value::as_str).unwrap_or_default().to_string()
}

/// Accept для HTML-скрап-сайтов, которые ветвятся по заголовку (напр. mangapoisk
/// на Inertia отдаёт по `Accept: application/json` пустой JSON вместо каталога).
pub(crate) const HTML_ACCEPT: &str =
    "text/html,application/xhtml+xml,application/xml;q=0.9,*/*;q=0.8";

/// Порт `base.py::_headers` + клиента: UA/Accept (+ Bearer-токен),
/// редиректы reqwest следует по умолчанию (как follow_redirects=True).
pub(crate) fn base_client(user_agent: &str, token: Option<&str>) -> reqwest::Client {
    base_client_accept(user_agent, token, JSON_ACCEPT)
}

/// Accept по умолчанию (JSON-API и всё прочее).
pub(crate) const JSON_ACCEPT: &str = "application/json, text/plain, */*";

/// Как `base_client`, но с явным `Accept` (для HTML-сайтов — `HTML_ACCEPT`).
pub(crate) fn base_client_accept(
    user_agent: &str,
    token: Option<&str>,
    accept: &str,
) -> reqwest::Client {
    let mut headers = reqwest::header::HeaderMap::new();
    if let Ok(v) = reqwest::header::HeaderValue::from_str(accept) {
        headers.insert(reqwest::header::ACCEPT, v);
    }
    if let Some(t) = token {
        let t = t.trim();
        // Сессионные сайты (readmanga/mangahub/inkstory/…) хранят авторизацию в
        // куках, а не в bearer-токене: захват кладёт готовую строку "Cookie: …".
        // Её шлём как заголовок Cookie, а не Authorization.
        if let Some(jar) = t
            .strip_prefix("Cookie: ")
            .or_else(|| t.strip_prefix("cookie: "))
        {
            if let Ok(v) = reqwest::header::HeaderValue::from_str(jar) {
                headers.insert(reqwest::header::COOKIE, v);
            }
        } else {
            // «Bearer …» и «Basic …» (HTTP Basic Auth) шлём как есть.
            let lower = t.to_lowercase();
            let value = if lower.starts_with("bearer ") || lower.starts_with("basic ") {
                t.to_string()
            } else {
                format!("Bearer {t}")
            };
            // Токен с недопустимыми для заголовка символами просто не шлём.
            if let Ok(v) = reqwest::header::HeaderValue::from_str(&value) {
                headers.insert(reqwest::header::AUTHORIZATION, v);
            }
        }
    }
    builder(user_agent, headers)
        .build()
        .expect("reqwest-клиент собирается")
}

fn builder(user_agent: &str, headers: reqwest::header::HeaderMap) -> reqwest::ClientBuilder {
    crate::http::client_builder()
        .user_agent(user_agent)
        .timeout(Duration::from_secs_f64(config::REQUEST_TIMEOUT_SECS))
        .default_headers(headers)
}

/// Клиент сайта, чья сессия ротируется (ReadManga: remember-me). Cookie-токен
/// идёт не статичным заголовком, а через общий jar, который обновляется
/// `Set-Cookie` ответов (см. `session_jar`); прочие токены — как `base_client_accept`.
pub(crate) fn rotating_client(
    source_id: &str,
    base_url: &str,
    user_agent: &str,
    token: Option<&str>,
    accept: &str,
    send_remember_me: bool,
) -> reqwest::Client {
    let jar = token.and_then(|t| crate::session_jar::SessionJar::shared(source_id, t, base_url));
    match jar {
        Some(jar) => session_client(jar, user_agent, accept, send_remember_me),
        None => base_client_accept(user_agent, token, accept),
    }
}

/// Клиент, берущий куки из jar'а и отдающий ему `Set-Cookie` ответов.
pub(crate) fn session_client(
    jar: std::sync::Arc<crate::session_jar::SessionJar>,
    user_agent: &str,
    accept: &str,
    send_remember_me: bool,
) -> reqwest::Client {
    let mut headers = reqwest::header::HeaderMap::new();
    if let Ok(v) = reqwest::header::HeaderValue::from_str(accept) {
        headers.insert(reqwest::header::ACCEPT, v);
    }
    let view = crate::session_jar::JarView::new(jar, send_remember_me);
    builder(user_agent, headers)
        .cookie_provider(std::sync::Arc::new(view))
        .build()
        .expect("reqwest-клиент собирается")
}
