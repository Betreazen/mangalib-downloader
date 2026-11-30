//! Мастер-токены (D32): в момент запроса отдаётся ТЕКУЩИЙ личный токен донора,
//! поэтому перелогин админа на сайте обновляет мастер сам.
//! Для модулей (трекер S3): [`master_token`] и [`personal_token`].
use std::collections::BTreeMap;

use axum::{extract::State, routing::get, Json, Router};
use mangadl_sync::{Kind, MASTER_SOURCES};
use rusqlite::{OptionalExtension, Transaction};

use crate::crypto::TokenCipher;
use crate::db::Migration;
use crate::error::ApiError;
use crate::modules::Module;
use crate::state::AppState;
use crate::sync::store;
use crate::AuthUser;

const MIGRATIONS: &[Migration] = &[Migration {
    name: "001_master",
    sql: "CREATE TABLE master(
  source_id TEXT PRIMARY KEY,
  from_user TEXT NOT NULL REFERENCES users(id) ON DELETE CASCADE);",
}];

pub const MODULE: Module = Module {
    name: "tokens",
    migrations: MIGRATIONS,
    routes,
    ..Module::EMPTY
};

fn routes() -> Router<AppState> {
    Router::new().route("/v1/tokens/master", get(master))
}

/// Личный токен пользователя для сайта (расшифрованный), если есть.
pub fn personal_token(
    tx: &Transaction,
    cipher: &TokenCipher,
    user: &str,
    source: &str,
) -> Result<Option<String>, ApiError> {
    let rec = store::get(tx, cipher, user, Kind::SiteToken, "", source)?;
    Ok(rec
        .and_then(|r| r.value)
        .and_then(|v| v.get("token")?.as_str().map(String::from)))
}

/// Мастер-токен сайта: текущий личный токен донора; только для `MASTER_SOURCES`.
pub fn master_token(
    tx: &Transaction,
    cipher: &TokenCipher,
    source: &str,
) -> Result<Option<String>, ApiError> {
    if !MASTER_SOURCES.contains(&source) {
        return Ok(None);
    }
    let donor: Option<String> = tx
        .query_row(
            "SELECT from_user FROM master WHERE source_id=?1",
            [source],
            |r| r.get(0),
        )
        .optional()?;
    match donor {
        Some(d) => personal_token(tx, cipher, &d, source),
        None => Ok(None),
    }
}

async fn master(
    State(st): State<AppState>,
    _u: AuthUser,
) -> Result<Json<BTreeMap<String, String>>, ApiError> {
    let st2 = st.clone();
    st.db
        .call(move |c| {
            let tx = c.transaction()?;
            let mut out = BTreeMap::new();
            for source in MASTER_SOURCES {
                if let Some(token) = master_token(&tx, &st2.cipher, source)? {
                    out.insert(source.to_string(), token);
                }
            }
            Ok(Json(out))
        })
        .await
}
