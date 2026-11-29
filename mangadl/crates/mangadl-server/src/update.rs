//! Модуль update (S4, спека §9): раздача релизов для Tauri updater —
//! `GET /v1/update/latest.json` и `/v1/update/files/<имя>` из каталога
//! `MANGADL_RELEASES` (его наполняет `scripts/release.ps1`). Маршрут
//! публичный — без входа и без 426: иначе слишком старый клиент не смог бы
//! обновиться (D46/Q-S4-3). Пути за пределы каталога ServeDir не отдаёт.
use std::path::PathBuf;

use axum::Router;
use tower_http::services::ServeDir;

use crate::modules::Module;
use crate::state::AppState;

pub const MODULE: Module = Module {
    name: "update",
    public_routes,
    ..Module::EMPTY
};

/// ENV каталога релизов (`latest.json` + `files/`).
pub const RELEASES_ENV: &str = "MANGADL_RELEASES";

/// Каталог релизов: `MANGADL_RELEASES` или `releases` в текущей папке.
pub fn releases_dir() -> PathBuf {
    std::env::var_os(RELEASES_ENV)
        .filter(|v| !v.is_empty())
        .map(PathBuf::from)
        .unwrap_or_else(|| PathBuf::from("releases"))
}

fn public_routes() -> Router<AppState> {
    Router::new().nest_service("/v1/update", ServeDir::new(releases_dir()))
}
