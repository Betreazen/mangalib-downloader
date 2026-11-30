//! Сессии устройств, экстрактор AuthUser, отзыв устройства и проверка версии
//! клиента (спека §6, §7, §16).
pub mod google;
pub mod routes;

use axum::{
    extract::{FromRequestParts, Request, State},
    http::{request::Parts, StatusCode},
    middleware::Next,
    response::{IntoResponse, Response},
};
use sha2::{Digest, Sha256};

use crate::crypto::TokenCipher;
use crate::error::ApiError;
use crate::modules::Module;
use crate::state::AppState;

/// Скольжение сессии: каждый запрос продлевает на 180 дней.
pub const SESSION_TTL_MS: i64 = 180 * 24 * 3600 * 1000;

/// Авторизованное устройство. Обработчик берёт его аргументом — и только.
#[derive(Clone, Debug)]
pub struct AuthUser {
    pub user_id: String,
    pub device_id: String,
}

pub fn hash_token(token: &str) -> Vec<u8> {
    Sha256::digest(token.as_bytes()).to_vec()
}

/// Новая сессия: 256 бит случайных (hex), в БД только SHA-256.
pub fn create_session(
    conn: &rusqlite::Connection,
    user_id: &str,
    device_id: &str,
    now: i64,
) -> rusqlite::Result<String> {
    let token = hex::encode(rand::random::<[u8; 32]>());
    conn.execute(
        "INSERT INTO sessions(token_hash, device_id, user_id, expires_at) VALUES (?1, ?2, ?3, ?4)",
        (hash_token(&token), device_id, user_id, now + SESSION_TTL_MS),
    )?;
    Ok(token)
}

fn bearer(parts: &Parts) -> Option<String> {
    parts
        .headers
        .get(axum::http::header::AUTHORIZATION)?
        .to_str()
        .ok()?
        .strip_prefix("Bearer ")
        .map(String::from)
}

impl FromRequestParts<AppState> for AuthUser {
    type Rejection = ApiError;

    async fn from_request_parts(parts: &mut Parts, st: &AppState) -> Result<Self, ApiError> {
        let token = bearer(parts).ok_or_else(ApiError::unauthorized)?;
        let now = st.now_ms();
        st.db
            .call(move |c| {
                let hash = hash_token(&token);
                let found = c.query_row(
                    "SELECT user_id, device_id FROM sessions WHERE token_hash=?1 AND expires_at>?2",
                    (&hash, now),
                    |r| {
                        Ok(AuthUser {
                            user_id: r.get(0)?,
                            device_id: r.get(1)?,
                        })
                    },
                );
                let user = match found {
                    Ok(u) => u,
                    Err(rusqlite::Error::QueryReturnedNoRows) => {
                        return Err(ApiError::unauthorized())
                    }
                    Err(e) => return Err(e.into()),
                };
                c.execute(
                    "UPDATE sessions SET expires_at=?1 WHERE token_hash=?2",
                    (now + SESSION_TTL_MS, &hash),
                )?;
                c.execute(
                    "UPDATE devices SET last_seen=?1 WHERE id=?2",
                    (now, &user.device_id),
                )?;
                Ok(user)
            })
            .await
    }
}

/// Контекст хука отзыва. Хуки пишут через `sync::store` и **не пишут
/// site_token** (у CLI `admin revoke` может не быть настоящего ключа).
pub struct RevokeCtx<'a> {
    pub cipher: &'a TokenCipher,
    pub user_id: &'a str,
    pub device_id: &'a str,
    pub now_ms: i64,
}

pub type RevokeHook = fn(&rusqlite::Transaction, &RevokeCtx) -> Result<(), ApiError>;

/// Отзыв устройства: его сессии + хуки модулей, одной транзакцией.
/// Зовут: /v1/auth/logout, admin revoke / revoke-user, DELETE /v1/devices/{id} (S4).
/// HTTP берёт хуки из `st.revoke_hooks`, CLI — `hooks_of(&modules())`; после
/// коммита HTTP-вызывающий шлёт `Event::RecordsChanged`.
pub fn revoke_device(
    tx: &rusqlite::Transaction,
    hooks: &[RevokeHook],
    ctx: &RevokeCtx,
) -> Result<(), ApiError> {
    tx.execute("DELETE FROM sessions WHERE device_id=?1", [ctx.device_id])?;
    for hook in hooks {
        hook(tx, ctx)?;
    }
    Ok(())
}

pub fn hooks_of(modules: &[Module]) -> Vec<RevokeHook> {
    modules.iter().filter_map(|m| m.on_device_revoked).collect()
}

/// `X-MangaDL-Version` ниже минимума (или нет заголовка) → 426.
/// Публичные маршруты модулей (`public_routes`) этот слой не проходят.
pub async fn version_gate(State(st): State<AppState>, req: Request, next: Next) -> Response {
    let ver = req
        .headers()
        .get(mangadl_sync::VERSION_HEADER)
        .and_then(|v| v.to_str().ok())
        .unwrap_or("0")
        .to_string();
    let default = st.config.min_client.clone();
    let min = st
        .db
        .call(move |c| Ok(crate::core::min_client(c, &default)))
        .await
        .unwrap_or_default();
    if mangadl_sync::version_lt(&ver, &min) {
        return ApiError::new(
            StatusCode::UPGRADE_REQUIRED,
            "upgrade_required",
            format!("обновите приложение: нужна версия {min} или новее"),
        )
        .into_response();
    }
    next.run(req).await
}
