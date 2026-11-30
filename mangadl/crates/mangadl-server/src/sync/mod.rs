//! Модуль sync: /v1/sync (спека §6) + склейка дублей (dedup.rs).
//! Для модулей: `store::write_as_server` (трекер S3), `store::get` (чтение,
//! site_token расшифровывается), `store::merge_one` (хуки внутри транзакции).
pub mod dedup;
pub mod store;

use axum::{extract::State, http::StatusCode, routing::post, Json, Router};
use mangadl_sync::{SyncRequest, SyncResponse, PUSH_LIMIT};

use crate::db::Migration;
use crate::error::ApiError;
use crate::modules::Module;
use crate::state::{AppState, Event};
use crate::AuthUser;

const MIGRATIONS: &[Migration] = &[Migration {
    name: "001_records",
    sql: "
CREATE TABLE records(
  user_id TEXT NOT NULL REFERENCES users(id) ON DELETE CASCADE,
  kind TEXT NOT NULL, scope TEXT NOT NULL, key TEXT NOT NULL,
  value BLOB, updated_at INTEGER NOT NULL, device TEXT NOT NULL, seq INTEGER NOT NULL,
  PRIMARY KEY(user_id, kind, scope, key));
CREATE INDEX records_seq ON records(user_id, seq);
CREATE TABLE aliases(
  user_id TEXT NOT NULL REFERENCES users(id) ON DELETE CASCADE,
  from_uid TEXT NOT NULL, to_uid TEXT NOT NULL, seq INTEGER NOT NULL,
  PRIMARY KEY(user_id, from_uid));
",
}];

pub const MODULE: Module = Module {
    name: "sync",
    migrations: MIGRATIONS,
    routes,
    ..Module::EMPTY
};

fn routes() -> Router<AppState> {
    Router::new().route("/v1/sync", post(sync))
}

async fn sync(
    State(st): State<AppState>,
    u: AuthUser,
    Json(req): Json<SyncRequest>,
) -> Result<Json<SyncResponse>, ApiError> {
    if req.push.len() > PUSH_LIMIT {
        return Err(ApiError::new(
            StatusCode::PAYLOAD_TOO_LARGE,
            "push_too_big",
            format!("не больше {PUSH_LIMIT} записей за запрос"),
        ));
    }
    let now = st.now_ms();
    let st2 = st.clone();
    let user_id = u.user_id.clone();
    let (resp, changed) = st
        .db
        .call(move |c| {
            let tx = c.transaction()?;
            let (mut resp, changed) = store::apply_sync(&tx, &st2.cipher, &user_id, req, now)?;
            resp.nick = tx.query_row("SELECT nick FROM users WHERE id=?1", [&user_id], |r| {
                r.get(0)
            })?;
            tx.commit()?;
            Ok((resp, changed))
        })
        .await?;
    if let Some(seq) = changed {
        let _ = st.events.send(Event::RecordsChanged {
            user_id: u.user_id,
            seq,
            device_id: u.device_id,
        });
    }
    Ok(Json(resp))
}
