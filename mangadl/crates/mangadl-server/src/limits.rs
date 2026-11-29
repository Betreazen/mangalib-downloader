//! Лимиты (спека §6): тело ≤ 2 МБ, `rate_per_min` на сессию. Вход по IP — задача 9.
use axum::{extract::DefaultBodyLimit, Router};

use crate::state::AppState;

pub const MAX_BODY: usize = 2 * 1024 * 1024;

/// Слои защищённых маршрутов. ponytail: лимит частоты — задача 9 (tower_governor).
pub fn apply(routes: Router<AppState>, _st: AppState) -> Router<AppState> {
    routes.layer(DefaultBodyLimit::max(MAX_BODY))
}
