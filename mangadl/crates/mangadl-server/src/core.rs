//! Модуль core: пользователи, устройства, сессии, server_meta, /v1/health.
use axum::{extract::State, routing::get, Json, Router};
use mangadl_sync::Health;

use crate::db::Migration;
use crate::modules::Module;
use crate::state::AppState;

const MIGRATIONS: &[Migration] = &[Migration {
    name: "001_init",
    sql: "
CREATE TABLE users(
  id TEXT PRIMARY KEY, google_sub TEXT UNIQUE, email TEXT NOT NULL,
  nick TEXT, nick_lower TEXT UNIQUE, created_at INTEGER NOT NULL,
  seq INTEGER NOT NULL DEFAULT 0);
CREATE TABLE allowed_emails(email TEXT PRIMARY KEY);
CREATE TABLE devices(
  id TEXT PRIMARY KEY, user_id TEXT NOT NULL REFERENCES users(id) ON DELETE CASCADE,
  name TEXT NOT NULL, platform TEXT NOT NULL, app_version TEXT NOT NULL DEFAULT '',
  install_id TEXT, created_at INTEGER NOT NULL, last_seen INTEGER NOT NULL,
  UNIQUE(user_id, install_id));
CREATE TABLE sessions(
  token_hash BLOB PRIMARY KEY,
  device_id TEXT NOT NULL REFERENCES devices(id) ON DELETE CASCADE,
  user_id TEXT NOT NULL REFERENCES users(id) ON DELETE CASCADE,
  expires_at INTEGER NOT NULL);
CREATE TABLE server_meta(key TEXT PRIMARY KEY, value TEXT NOT NULL);
",
}];

pub const MODULE: Module = Module {
    name: "core",
    migrations: MIGRATIONS,
    public_routes,
    ..Module::EMPTY
};

fn public_routes() -> Router<AppState> {
    Router::new().route("/v1/health", get(health))
}

/// Действующий минимум версии клиента: server_meta перекрывает ENV.
pub fn min_client(conn: &rusqlite::Connection, default: &str) -> String {
    conn.query_row(
        "SELECT value FROM server_meta WHERE key='min_client'",
        [],
        |r| r.get(0),
    )
    .unwrap_or_else(|_| default.to_string())
}

async fn health(State(st): State<AppState>) -> Json<Health> {
    let default = st.config.min_client.clone();
    let min = st
        .db
        .call(move |c| Ok(min_client(c, &default)))
        .await
        .unwrap_or_default();
    Json(Health {
        version: env!("CARGO_PKG_VERSION").into(),
        min_client: min,
    })
}
