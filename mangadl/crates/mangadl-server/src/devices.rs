//! Модуль devices (S4, спека §5): список своих устройств и «Выйти на нём».
//! Отзыв идёт через `auth::revoke_device` — те же хуки, что у logout и CLI.
//! Хук S4 (tombstones инвентаря и правил, `cancelled` у ожидающих команд)
//! подключается, когда у S1 появится `sync::store` (задача 6).
use axum::{
    extract::{Path, State},
    http::StatusCode,
    routing::{delete, get},
    Json, Router,
};
use serde::{Deserialize, Serialize};

use crate::auth::{revoke_device, AuthUser, RevokeCtx};
use crate::error::ApiError;
use crate::modules::Module;
use crate::state::AppState;

pub const MODULE: Module = Module {
    name: "devices",
    routes,
    ..Module::EMPTY
};

/// Строка «Мои устройства» (UI-SPEC «Настройки → Аккаунт»). Сколько глав на
/// устройстве, клиент считает сам по записям `inventory`.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct DeviceRow {
    pub id: String,
    pub name: String,
    pub platform: String,
    pub app_version: String,
    pub created_at: i64,
    pub last_seen: i64,
    /// Устройство, с которого пришёл запрос.
    pub current: bool,
}

fn routes() -> Router<AppState> {
    Router::new()
        .route("/v1/devices", get(list))
        .route("/v1/devices/{id}", delete(revoke))
}

async fn list(State(st): State<AppState>, u: AuthUser) -> Result<Json<Vec<DeviceRow>>, ApiError> {
    st.db
        .call(move |c| {
            let mut q = c.prepare(
                "SELECT id, name, platform, app_version, created_at, last_seen FROM devices
                 WHERE user_id=?1 ORDER BY last_seen DESC, id",
            )?;
            let rows = q
                .query_map([&u.user_id], |r| {
                    let id: String = r.get(0)?;
                    Ok(DeviceRow {
                        current: id == u.device_id,
                        id,
                        name: r.get(1)?,
                        platform: r.get(2)?,
                        app_version: r.get(3)?,
                        created_at: r.get(4)?,
                        last_seen: r.get(5)?,
                    })
                })?
                .collect::<rusqlite::Result<Vec<_>>>()?;
            Ok(Json(rows))
        })
        .await
}

/// «Выйти на нём»: сессии устройства + хуки модулей одной транзакцией.
/// Чужое или несуществующее устройство — 404 (не раскрываем, что оно есть).
async fn revoke(
    State(st): State<AppState>,
    u: AuthUser,
    Path(id): Path<String>,
) -> Result<StatusCode, ApiError> {
    let state = st.clone();
    st.db
        .call(move |c| {
            let tx = c.transaction()?;
            let mine: bool = tx.query_row(
                "SELECT EXISTS(SELECT 1 FROM devices WHERE id=?1 AND user_id=?2)",
                (&id, &u.user_id),
                |r| r.get(0),
            )?;
            if !mine {
                return Err(ApiError::new(
                    StatusCode::NOT_FOUND,
                    "not_found",
                    "устройство не найдено",
                ));
            }
            let ctx = RevokeCtx {
                cipher: &state.cipher,
                user_id: &u.user_id,
                device_id: &id,
                now_ms: state.now_ms(),
            };
            revoke_device(&tx, &state.revoke_hooks, &ctx)?;
            tx.commit()?;
            Ok(StatusCode::NO_CONTENT)
        })
        .await
}
