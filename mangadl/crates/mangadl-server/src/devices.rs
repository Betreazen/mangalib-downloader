//! Модуль devices (S4, спека §5): список своих устройств и «Выйти на нём».
//! Отзыв идёт через `auth::revoke_device` — те же хуки, что у logout и CLI.
//! Хук S4 [`on_revoked`] (спека §5.2): tombstones инвентаря и правил
//! отозванного устройства + `cancelled` у ожидающих его команд.
use axum::{
    extract::{Path, State},
    http::StatusCode,
    routing::{delete, get},
    Json, Router,
};
use serde::{Deserialize, Serialize};

use mangadl_sync::{Kind, Record};
use rusqlite::Transaction;

use crate::auth::{revoke_device, AuthUser, RevokeCtx};
use crate::error::ApiError;
use crate::modules::Module;
use crate::state::{AppState, Event};
use crate::sync::store::{self, SERVER_DEVICE};

pub const MODULE: Module = Module {
    name: "devices",
    routes,
    on_device_revoked: Some(on_revoked),
    ..Module::EMPTY
};

/// Записи устройства (key = его device_id), которые пропадают вместе с ним.
const DEVICE_KINDS: [Kind; 3] = [Kind::Inventory, Kind::Autodl, Kind::AutodlRule];

/// Запись сервера, которая точно перекрывает хранимую: отзыв авторитетен,
/// поэтому без LWW, но время не меньше хранимого + 1 (часы устройства могли
/// убежать вперёд в пределах допуска синка).
fn put_over(tx: &Transaction, ctx: &RevokeCtx, mut r: Record) -> Result<(), ApiError> {
    let cur = store::get(tx, ctx.cipher, ctx.user_id, r.kind, &r.scope, &r.key)?;
    r.updated_at = ctx.now_ms.max(cur.map_or(0, |c| c.updated_at + 1));
    store::put(tx, ctx.cipher, ctx.user_id, &r)?;
    Ok(())
}

/// Хук отзыва (logout, «Выйти на нём», `admin revoke`): главы и правила
/// устройства исчезают у остальных, а команды, которые оно не успело
/// принять, получают `cancelled`. site_token не трогает (контракт хуков).
fn on_revoked(tx: &Transaction, ctx: &RevokeCtx) -> Result<(), ApiError> {
    let mut gone: Vec<(String, String)> = Vec::new();
    {
        let mut q = tx.prepare(
            "SELECT kind, scope FROM records
             WHERE user_id=?1 AND key=?2 AND value IS NOT NULL AND kind IN (?3, ?4, ?5)",
        )?;
        let rows = q.query_map(
            (
                ctx.user_id,
                ctx.device_id,
                DEVICE_KINDS[0].as_str(),
                DEVICE_KINDS[1].as_str(),
                DEVICE_KINDS[2].as_str(),
            ),
            |r| Ok((r.get(0)?, r.get(1)?)),
        )?;
        for row in rows {
            gone.push(row?);
        }
    }
    for (kind, scope) in gone {
        let Some(kind) = Kind::parse(&kind) else {
            continue;
        };
        put_over(tx, ctx, tombstone(kind, scope, ctx.device_id.to_string()))?;
    }

    // Команды для этого устройства без статуса — отменить.
    let mut pending: Vec<String> = Vec::new();
    {
        let mut q = tx.prepare(
            "SELECT c.key, c.value FROM records c
             WHERE c.user_id=?1 AND c.kind=?2 AND c.scope='' AND c.value IS NOT NULL
               AND NOT EXISTS (SELECT 1 FROM records s WHERE s.user_id=c.user_id
                   AND s.kind=?3 AND s.scope='' AND s.key=c.key AND s.value IS NOT NULL)",
        )?;
        let rows = q.query_map(
            (
                ctx.user_id,
                Kind::Command.as_str(),
                Kind::CommandState.as_str(),
            ),
            |r| Ok((r.get::<_, String>(0)?, r.get::<_, Vec<u8>>(1)?)),
        )?;
        for row in rows {
            let (id, value) = row?;
            let target = serde_json::from_slice::<serde_json::Value>(&value)
                .ok()
                .and_then(|v| v["target"].as_str().map(String::from));
            if target.as_deref() == Some(ctx.device_id) {
                pending.push(id);
            }
        }
    }
    for id in pending {
        let state = serde_json::json!({
            "state": "cancelled",
            "error": "устройство вышло из аккаунта",
            "at": ctx.now_ms,
        });
        put_over(
            tx,
            ctx,
            record(Kind::CommandState, String::new(), id, Some(state)),
        )?;
    }
    Ok(())
}

fn record(kind: Kind, scope: String, key: String, value: Option<serde_json::Value>) -> Record {
    Record {
        kind,
        scope,
        key,
        value,
        updated_at: 0,
        device: SERVER_DEVICE.into(),
    }
}

fn tombstone(kind: Kind, scope: String, key: String) -> Record {
    record(kind, scope, key, None)
}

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
    let (user_id, device_id) = (u.user_id.clone(), u.device_id.clone());
    let seq = st
        .db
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
            let seq = store::current_seq(&tx, &u.user_id)?;
            tx.commit()?;
            Ok(seq)
        })
        .await?;
    // Как logout: остальные устройства подтянут tombstones сразу (SSE S3).
    let _ = st.events.send(Event::RecordsChanged {
        user_id,
        seq,
        device_id,
    });
    Ok(StatusCode::NO_CONTENT)
}
