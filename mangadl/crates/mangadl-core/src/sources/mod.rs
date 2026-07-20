//! Адаптеры источников. Фаза 2: senkuro + семейство *Lib.
//! Фаза 3: remanga/inkstory/mangadex/mangahub/shikimori + заглушки.

pub mod inkstory;
pub mod liblib;
pub mod mangadex;
pub mod mangahub;
pub mod remanga;
pub mod senkuro;
pub mod shikimori;
pub mod stubs;

use std::time::Duration;

use serde_json::Value;

use crate::config;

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

/// Порт `base.py::_headers` + клиента: UA/Accept (+ Bearer-токен),
/// редиректы reqwest следует по умолчанию (как follow_redirects=True).
pub(crate) fn base_client(user_agent: &str, token: Option<&str>) -> reqwest::Client {
    let mut headers = reqwest::header::HeaderMap::new();
    headers.insert(
        reqwest::header::ACCEPT,
        reqwest::header::HeaderValue::from_static("application/json, text/plain, */*"),
    );
    if let Some(t) = token {
        let t = t.trim();
        // Сессионные сайты (readmanga/mangahub/shikimori/…) хранят авторизацию в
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
            let value = if t.to_lowercase().starts_with("bearer ") {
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
    reqwest::Client::builder()
        .user_agent(user_agent)
        .timeout(Duration::from_secs_f64(config::REQUEST_TIMEOUT_SECS))
        .default_headers(headers)
        .build()
        .expect("reqwest-клиент собирается")
}
