//! mangadl-server: сервер аккаунтов и синхронизации v3 (спека S1).
//! Точки расширения для S3/S4 — `modules.rs`, `AuthUser`, `state::Event`,
//! `auth::revoke_device`, фича `testkit` (docs/ARCHITECTURE.md «Сервер v3»).
pub mod admin;
pub mod auth;
pub mod config;
pub mod core;
pub mod crypto;
pub mod db;
pub mod devices; // S4
pub mod error;
pub mod events;
pub mod limits;
pub mod modules;
pub mod reports;
pub mod state;
pub mod sync;
#[cfg(feature = "testkit")]
pub mod testkit;
pub mod tokens;
pub mod tracker;
pub mod update; // S4

pub use auth::AuthUser;
pub use error::ApiError;

use std::sync::Arc;

use axum::Router;

use crate::auth::google::GoogleVerifier;
use crate::config::Config;
use crate::crypto::TokenCipher;
use crate::db::Db;
use crate::modules::Module;
use crate::state::{AppState, Clock, Inner};

/// Мигрирует БД под данный список модулей и собирает состояние.
pub fn build_state(
    config: Config,
    db: Db,
    google: GoogleVerifier,
    modules: &[Module],
) -> rusqlite::Result<AppState> {
    db::migrate(&mut db.lock(), modules)?;
    let (events, _) = tokio::sync::broadcast::channel(256);
    let cipher = TokenCipher::new(config.token_key);
    let revoke_hooks = auth::hooks_of(modules);
    Ok(AppState(Arc::new(Inner {
        db,
        config,
        google,
        cipher,
        events,
        clock: Clock::default(),
        revoke_hooks,
    })))
}

/// Роутер: защищённые маршруты модулей под проверкой версии и лимитами +
/// публичные маршруты без них; трассировка — на всё.
pub fn build_app(state: AppState, modules: &[Module]) -> Router {
    let gated = modules
        .iter()
        .fold(Router::new(), |r, m| r.merge((m.routes)()));
    let public = modules
        .iter()
        .fold(Router::new(), |r, m| r.merge((m.public_routes)()));
    limits::apply(gated, state.clone())
        .layer(axum::middleware::from_fn_with_state(
            state.clone(),
            auth::version_gate,
        ))
        .merge(public)
        .layer(tower_http::trace::TraceLayer::new_for_http())
        .with_state(state)
}
