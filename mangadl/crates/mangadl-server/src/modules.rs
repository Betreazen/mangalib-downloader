//! Сервер = список модулей. Встроить модуль S3/S4: `pub const MODULE` в своём
//! файле (`Module { name: "devices", routes, ..Module::EMPTY }`) + одна
//! строка в `modules()`. Порядок важен для миграций с FK: core — первым.
use axum::Router;

use crate::auth::RevokeHook;
use crate::db::Migration;
use crate::state::AppState;

pub struct Module {
    pub name: &'static str,
    pub migrations: &'static [Migration],
    /// Маршруты с полными путями (`/v1/...`) под проверкой версии (426) и
    /// лимитом на сессию; авторизация — экстрактор `AuthUser` в обработчике.
    pub routes: fn() -> Router<AppState>,
    /// Маршруты без проверки версии и лимита на сессию (`/v1/health`, `/v1/update/*` S4).
    pub public_routes: fn() -> Router<AppState>,
    /// Фоновая задача (трекер S3): вызывается один раз в `serve` после миграций.
    pub start: Option<fn(AppState)>,
    /// Реакция на отзыв/выход устройства — в той же транзакции (S4: tombstones).
    pub on_device_revoked: Option<RevokeHook>,
}

impl Module {
    /// База для `Module { name, routes, ..Module::EMPTY }`.
    pub const EMPTY: Module = Module {
        name: "",
        migrations: &[],
        routes: Router::new,
        public_routes: Router::new,
        start: None,
        on_device_revoked: None,
    };
}

pub fn modules() -> Vec<Module> {
    vec![
        crate::core::MODULE,
        crate::auth::routes::MODULE,
        // S1 (задачи 6–9): sync, tokens, reports.
        crate::events::MODULE,
        // S3: crate::tracker::MODULE — после синка S1 (нужна таблица records)
        // S4: crate::devices::MODULE, crate::update::MODULE
    ]
}
