//! HTTP-движок: общий клиент, rate-limit (governor), ретраи 429/5xx/Retry-After.
//! Порт `mangalib_dl/ratelimit.py` — поведение 1:1 (паритет-чеклист).

use std::collections::HashMap;
use std::num::NonZeroU32;
use std::time::Duration;

use governor::Quota;

use crate::{config, error::SourceError};

/// Лимитер на системных монотонных часах (std `Instant`), а не на `quanta`
/// (часы governor по умолчанию): на x86_64 quanta читает TSC, а в виртуалке
/// (эмулятор Android x86_64) TSC скачет между vCPU — `until_ready()` вычислял
/// ожидание далеко в будущем, и скачка вставала навсегда (S5-07, ~9% прогонов
/// download-bg; потоки спят, таймауты reqwest не срабатывают — ждёт лимитер).
pub type Limiter = governor::RateLimiter<
    governor::state::NotKeyed,
    governor::state::InMemoryState,
    governor::clock::MonotonicClock,
    governor::middleware::NoOpMiddleware<std::time::Instant>,
>;

/// Токен-бакет: не более `rps` запросов в секунду (с burst = ceil(rps),
/// как capacity = max(1, rate) в Python RateLimiter).
pub fn rate_limiter(rps: f64) -> Limiter {
    let rps = rps.max(0.1);
    let period = Duration::from_secs_f64(1.0 / rps);
    let burst = NonZeroU32::new((rps.ceil() as u32).max(1)).expect("burst >= 1");
    Limiter::direct_with_clock(
        Quota::with_period(period)
            .expect("period > 0")
            .allow_burst(burst),
        governor::clock::MonotonicClock,
    )
}

/// Параметры ретраев. Default = значения config.py (паритет);
/// в тестах подставляются маленькие паузы.
#[derive(Clone, Debug)]
pub struct RetryPolicy {
    pub max_retries: u32,
    pub backoff: f64,
    pub max_retry_after: f64,
}

impl Default for RetryPolicy {
    fn default() -> Self {
        Self {
            max_retries: config::MAX_RETRIES,
            backoff: config::RETRY_BACKOFF,
            max_retry_after: config::MAX_RETRY_AFTER,
        }
    }
}

/// Разбор заголовка Retry-After (секунды или HTTP-дата) — порт `parse_retry_after`.
pub fn parse_retry_after(value: Option<&str>, max: f64) -> Option<f64> {
    let v = value?.trim();
    if v.is_empty() {
        return None;
    }
    if v.bytes().all(|b| b.is_ascii_digit()) {
        return Some(v.parse::<f64>().unwrap_or(max).min(max));
    }
    let dt = chrono::DateTime::parse_from_rfc2822(v).ok()?;
    let delta = (dt.timestamp_millis() - chrono::Utc::now().timestamp_millis()) as f64 / 1000.0;
    Some(delta.clamp(0.0, max))
}

/// Android: набор корневых сертификатов, вшитый в бинарь (корни Mozilla).
///
/// reqwest с фичей `rustls` тянет `rustls-platform-verifier`, а тот на Android
/// требует JNI-инициализации и своих Java-классов в APK — без них КАЖДЫЙ
/// HTTPS-запрос падает паникой «Expect rustls-platform-verifier to be
/// initialized» (проверено в эмуляторе: паниковали все 14 источников разом).
/// Java-часть пришлось бы вносить в `gen/android`, а он генерируется заново
/// каждой `cargo tauri android init` — правка не пережила бы регенерацию.
/// Вшитые корни не требуют ни Java, ни JNI. Плата: пользовательские CA
/// системного хранилища (корпоративный MITM-прокси) на Android не видны;
/// desktop как раньше ходит через системный проверяльщик.
#[cfg(target_os = "android")]
fn android_tls() -> rustls::ClientConfig {
    let roots = rustls::RootCertStore {
        roots: webpki_roots::TLS_SERVER_ROOTS.to_vec(),
    };
    let mut cfg = rustls::ClientConfig::builder_with_provider(
        rustls::crypto::aws_lc_rs::default_provider().into(),
    )
    .with_safe_default_protocol_versions()
    .expect("aws-lc-rs поддерживает версии по умолчанию")
    .with_root_certificates(roots)
    .with_no_client_auth();
    // Готовому конфигу reqwest ALPN НЕ проставляет (в отличие от собственного) —
    // без этого списка HTTP/2 не согласовался бы.
    cfg.alpn_protocols = vec![b"h2".to_vec(), b"http/1.1".to_vec()];
    cfg
}

/// Единая заготовка reqwest-клиента: все клиенты крейта начинаются отсюда,
/// чтобы платформенная настройка TLS задавалась в одном месте.
pub fn client_builder() -> reqwest::ClientBuilder {
    let builder = reqwest::Client::builder();
    #[cfg(target_os = "android")]
    let builder = builder.tls_backend_preconfigured(android_tls());
    builder
}

/// Клиент СКАЧИВАНИЯ (пул соединений, браузерный UA, редиректы).
/// Для больших файлов (comx: глава-архив ~20МБ, особенно через VPN) тотальный
/// таймаут не годится — он режет медленную, но идущую загрузку на полуслове
/// («error decoding response body» ровно через REQUEST_TIMEOUT_SECS). Вместо
/// него `read_timeout` — потолок на КАЖДОЕ чтение тела (сбрасывается при
/// прогрессе): рвём только реально зависшее соединение, а качать можно долго.
pub fn default_client() -> Result<reqwest::Client, SourceError> {
    client_builder()
        .user_agent(config::USER_AGENT)
        .connect_timeout(Duration::from_secs_f64(config::REQUEST_TIMEOUT_SECS))
        .read_timeout(Duration::from_secs_f64(config::REQUEST_TIMEOUT_SECS))
        .build()
        .map_err(|e| SourceError::Http("client".into(), e.to_string()))
}

/// «HTTP 404», а если сайт увёл редиректом на другой путь, то
/// «HTTP 404 (редирект на /_c)»: так видны анти-бот-заглушки (comx), которые
/// иначе выглядят как «страницы нет».
fn status_message(status: u16, requested: &str, landed: &reqwest::Url) -> String {
    let moved = reqwest::Url::parse(requested).is_ok_and(|u| u.path() != landed.path());
    if moved {
        format!("HTTP {status} (редирект на {})", landed.path())
    } else {
        format!("HTTP {status}")
    }
}

/// Запрос с уважением лимитов: токен-бакет, ретраи, 429/Retry-After.
/// Порт `request_with_retries` из ratelimit.py.
pub async fn request_with_retries(
    client: &reqwest::Client,
    method: reqwest::Method,
    url: &str,
    // Пары, а не HashMap: *Lib-API требует повторяющиеся ключи (`fields[]`).
    query: Option<&[(String, String)]>,
    headers: Option<&HashMap<String, String>>,
    limiter: Option<&Limiter>,
    policy: &RetryPolicy,
) -> Result<reqwest::Response, SourceError> {
    let mut last_err = String::new();
    for attempt in 0..policy.max_retries {
        if let Some(l) = limiter {
            l.until_ready().await;
        }
        let mut req = client.request(method.clone(), url);
        if let Some(q) = query {
            req = req.query(q);
        }
        if let Some(h) = headers {
            for (k, v) in h {
                req = req.header(k, v);
            }
        }
        match req.send().await {
            Ok(resp) => {
                let status = resp.status().as_u16();
                if config::RETRY_STATUS.contains(&status) {
                    let retry_after = parse_retry_after(
                        resp.headers()
                            .get("Retry-After")
                            .and_then(|v| v.to_str().ok()),
                        policy.max_retry_after,
                    );
                    // Если сервер не подсказал — экспоненциальная пауза;
                    // 429 без подсказки — подождём подольше (>= 5 сек, как в Python).
                    let mut wait =
                        retry_after.unwrap_or_else(|| policy.backoff.powi(attempt as i32));
                    if status == 429 && retry_after.is_none() {
                        wait = wait.max(5.0);
                    }
                    last_err = format!("HTTP {status}");
                    if attempt < policy.max_retries - 1 {
                        tracing::warn!(url, status, wait, attempt, "throttling, ждём и повторяем");
                        tokio::time::sleep(Duration::from_secs_f64(wait)).await;
                        continue;
                    }
                } else if status == 423 {
                    // 423 Locked — платная глава/ранний доступ (remanga так
                    // отвечает на titles/chapters платных глав). Классифицируем
                    // как Locked для всех адаптеров: отчёт покажет «🔒 платная»,
                    // а не «ошибка сети».
                    tracing::debug!(url, %method, "HTTP 423 — платный контент");
                    return Err(SourceError::Locked(url.to_string()));
                } else if resp.status().is_client_error() || resp.status().is_server_error() {
                    // Неретраябельный статус — сразу ошибка (как raise_for_status).
                    tracing::debug!(url, status, %method, "неретраябельная ошибка HTTP");
                    return Err(SourceError::Http(
                        url.to_string(),
                        status_message(status, url, resp.url()),
                    ));
                } else {
                    tracing::debug!(url, status, %method, attempt, "HTTP ok");
                    return Ok(resp);
                }
            }
            Err(e) => {
                last_err = e.to_string();
                tracing::debug!(url, attempt, error = %e, "сетевая ошибка запроса");
                if attempt < policy.max_retries - 1 {
                    tokio::time::sleep(Duration::from_secs_f64(
                        policy.backoff.powi(attempt as i32),
                    ))
                    .await;
                }
            }
        }
    }
    Err(SourceError::Http(
        url.to_string(),
        format!(
            "Запрос не удался после {} попыток: {last_err}",
            policy.max_retries
        ),
    ))
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Лимитер на монотонных часах: burst отпускает сразу, дальше ждёт около
    /// периода — не «вечность» (регрессия S5-07: на quanta/TSC в эмуляторе
    /// until_ready() засыпал навсегда). Сам скачок TSC здесь не воспроизвести —
    /// тест держит поведение и тип часов (компилятор не даст вернуть quanta).
    #[tokio::test]
    async fn limiter_waits_about_one_period_after_burst() {
        let lim: Limiter = rate_limiter(20.0); // burst 20, период 50 мс
        let t0 = std::time::Instant::now();
        for _ in 0..20 {
            lim.until_ready().await;
        }
        assert!(
            t0.elapsed() < Duration::from_millis(30),
            "burst — без ожидания"
        );
        lim.until_ready().await;
        let waited = t0.elapsed();
        assert!(
            waited < Duration::from_millis(500),
            "после burst ждём ~период, а не {waited:?}"
        );
    }

    #[test]
    fn status_message_names_redirect_target_only_when_path_changed() {
        let landed = reqwest::Url::parse("https://s.test/_c?t=abc").unwrap();
        assert_eq!(
            status_message(404, "https://s.test/search/x", &landed),
            "HTTP 404 (редирект на /_c)"
        );
        // Query от req.query() — не редирект.
        let same = reqwest::Url::parse("https://s.test/search/x?q=1").unwrap();
        assert_eq!(
            status_message(404, "https://s.test/search/x", &same),
            "HTTP 404"
        );
        // Префикс «HTTP 403» сохраняется — по нему трекер S3 считает блоки.
        assert!(status_message(403, "https://s.test/a", &landed).starts_with("HTTP 403"));
    }

    #[test]
    fn retry_after_seconds() {
        assert_eq!(parse_retry_after(Some("7"), 120.0), Some(7.0));
    }

    #[test]
    fn retry_after_capped() {
        assert_eq!(parse_retry_after(Some("999"), 120.0), Some(120.0));
    }

    #[test]
    fn retry_after_http_date() {
        let future = (chrono::Utc::now() + chrono::Duration::seconds(30)).to_rfc2822();
        let parsed = parse_retry_after(Some(&future), 120.0).expect("дата разобрана");
        assert!((25.0..=31.0).contains(&parsed), "получили {parsed}");
    }

    #[test]
    fn retry_after_garbage_is_none() {
        assert_eq!(parse_retry_after(Some("soon"), 120.0), None);
        assert_eq!(parse_retry_after(None, 120.0), None);
    }
}
