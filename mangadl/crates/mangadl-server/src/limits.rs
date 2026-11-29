//! Лимиты (спека §6): тело ≤ 2 МБ; `rate_per_min` запросов на сессию
//! (ключ — заголовок Authorization); вход через Google — 10 в минуту на IP.
//! Превышение — 429 в обычном формате `{error, message}`.
use axum::{
    extract::DefaultBodyLimit,
    http::{Request, StatusCode},
    response::IntoResponse,
    Router,
};
use tower_governor::{
    governor::GovernorConfigBuilder,
    key_extractor::{KeyExtractor, SmartIpKeyExtractor},
    GovernorError, GovernorLayer,
};

use crate::error::ApiError;
use crate::state::AppState;

pub const MAX_BODY: usize = 2 * 1024 * 1024;
const LOGIN_PER_MIN: u32 = 10;

/// Ключ лимита — заголовок Authorization; без него — общий ключ «-».
#[derive(Clone)]
struct SessionKey;

impl KeyExtractor for SessionKey {
    type Key = String;

    fn extract<T>(&self, req: &Request<T>) -> Result<String, GovernorError> {
        Ok(req
            .headers()
            .get(axum::http::header::AUTHORIZATION)
            .and_then(|v| v.to_str().ok())
            .unwrap_or("-")
            .to_string())
    }
}

fn too_many(e: GovernorError) -> axum::response::Response {
    let wait = match e {
        GovernorError::TooManyRequests { wait_time, .. } => wait_time,
        _ => 1,
    };
    ApiError::new(
        StatusCode::TOO_MANY_REQUESTS,
        "rate_limited",
        format!("слишком много запросов — повторите через {wait} с"),
    )
    .into_response()
}

/// Бакет на `per_min` запросов: столько подряд, дальше равномерно за минуту.
fn period_ms(per_min: u32) -> u64 {
    (60_000 / u64::from(per_min.max(1))).max(1)
}

/// Слои защищённых маршрутов: размер тела + лимит на сессию.
pub fn apply(routes: Router<AppState>, st: AppState) -> Router<AppState> {
    let n = st.config.rate_per_min.max(1);
    let cfg = GovernorConfigBuilder::default()
        .key_extractor(SessionKey)
        .per_millisecond(period_ms(n))
        .burst_size(n)
        .finish()
        .expect("конфиг лимита на сессию");
    routes
        .layer(GovernorLayer::new(cfg).error_handler(too_many))
        .layer(DefaultBodyLimit::max(MAX_BODY))
}

/// Лимит входа по IP (за Caddy — X-Forwarded-For) на маршруты `r`.
pub fn login_limit(r: Router<AppState>) -> Router<AppState> {
    let cfg = GovernorConfigBuilder::default()
        .key_extractor(SmartIpKeyExtractor)
        .per_millisecond(period_ms(LOGIN_PER_MIN))
        .burst_size(LOGIN_PER_MIN)
        .finish()
        .expect("конфиг лимита входа");
    r.route_layer(GovernorLayer::new(cfg).error_handler(too_many))
}
