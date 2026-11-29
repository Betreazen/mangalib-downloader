//! /v1/auth/google, /v1/auth/logout, /v1/me, /v1/me/nick (спека §6–§8).
use axum::{
    extract::{Query, State},
    http::{HeaderMap, StatusCode},
    routing::{get, post, put},
    Json, Router,
};
use mangadl_sync::{
    AuthResponse, GoogleAuthRequest, Me, NickAvailability, NickRequest, UserInfo, NICK_RULES,
};
use rusqlite::{Connection, OptionalExtension};

use crate::auth::{create_session, revoke_device, AuthUser, RevokeCtx};
use crate::error::ApiError;
use crate::modules::Module;
use crate::state::{AppState, Event};

pub const MODULE: Module = Module {
    name: "auth",
    routes,
    ..Module::EMPTY
};

fn routes() -> Router<AppState> {
    // route_layer действует на уже добавленные маршруты: лимит по IP — только на вход.
    crate::limits::login_limit(Router::new().route("/v1/auth/google", post(google)))
        .route("/v1/auth/logout", post(logout))
        .route("/v1/me", get(me))
        .route("/v1/me/nick", put(set_nick))
        .route("/v1/nick/available", get(nick_available))
}

type UserRow = (String, Option<String>);

/// Пользователь по `sub`; иначе по email (заведён dev-session) с привязкой sub; иначе новый.
fn find_or_create_user(
    c: &Connection,
    sub: &str,
    email: &str,
    now: i64,
) -> rusqlite::Result<UserRow> {
    let row = |sql: &str, p: &str| {
        c.query_row(sql, [p], |r| Ok((r.get(0)?, r.get(1)?)))
            .optional()
    };
    if let Some(u) = row("SELECT id, nick FROM users WHERE google_sub=?1", sub)? {
        return Ok(u);
    }
    if let Some(u) = row("SELECT id, nick FROM users WHERE email=?1", email)? {
        c.execute("UPDATE users SET google_sub=?1 WHERE id=?2", (sub, &u.0))?;
        return Ok(u);
    }
    let id = uuid::Uuid::now_v7().to_string();
    c.execute(
        "INSERT INTO users(id, google_sub, email, created_at) VALUES (?1,?2,?3,?4)",
        (&id, sub, email, now),
    )?;
    Ok((id, None))
}

/// Q-S4-2: та же установка — то же устройство, его старые сессии гасятся.
fn device_for(
    c: &Connection,
    user_id: &str,
    req: &GoogleAuthRequest,
    app_version: &str,
    now: i64,
) -> rusqlite::Result<String> {
    let d = &req.device;
    let reused: Option<String> = match &d.install_id {
        Some(iid) => c
            .query_row(
                "SELECT id FROM devices WHERE user_id=?1 AND install_id=?2",
                (user_id, iid),
                |r| r.get(0),
            )
            .optional()?,
        None => None,
    };
    if let Some(id) = reused {
        c.execute(
            "UPDATE devices SET name=?1, platform=?2, app_version=?3, last_seen=?4 WHERE id=?5",
            (&d.name, &d.platform, app_version, now, &id),
        )?;
        c.execute("DELETE FROM sessions WHERE device_id=?1", [&id])?;
        return Ok(id);
    }
    let id = uuid::Uuid::now_v7().to_string();
    c.execute(
        "INSERT INTO devices(id, user_id, name, platform, app_version, install_id, created_at, last_seen)
         VALUES (?1,?2,?3,?4,?5,?6,?7,?7)",
        (&id, user_id, &d.name, &d.platform, app_version, &d.install_id, now),
    )?;
    Ok(id)
}

async fn google(
    State(st): State<AppState>,
    headers: HeaderMap,
    Json(req): Json<GoogleAuthRequest>,
) -> Result<Json<AuthResponse>, ApiError> {
    let claims = st
        .google
        .verify(&req.id_token, req.nonce.as_deref())
        .await?;
    let now = st.now_ms();
    let app_version = headers
        .get(mangadl_sync::VERSION_HEADER)
        .and_then(|v| v.to_str().ok())
        .unwrap_or_default()
        .to_string();
    st.db
        .call(move |c| {
            let email = claims.email.to_lowercase();
            let allowed: bool = c.query_row(
                "SELECT EXISTS(SELECT 1 FROM allowed_emails WHERE email=?1)",
                [&email],
                |r| r.get(0),
            )?;
            if !allowed {
                return Err(ApiError::new(
                    StatusCode::FORBIDDEN,
                    "not_allowed",
                    "аккаунт не допущен — напишите администратору",
                ));
            }
            let tx = c.transaction()?;
            let (user_id, nick) = find_or_create_user(&tx, &claims.sub, &email, now)?;
            let device_id = device_for(&tx, &user_id, &req, &app_version, now)?;
            let session = create_session(&tx, &user_id, &device_id, now)?;
            tx.commit()?;
            Ok(Json(AuthResponse {
                session,
                user: UserInfo { id: user_id, nick },
                device_id,
            }))
        })
        .await
}

/// Выход = отзыв устройства (S4 5.2): сессии + хуки модулей, затем событие для SSE.
async fn logout(State(st): State<AppState>, u: AuthUser) -> Result<StatusCode, ApiError> {
    let now = st.now_ms();
    let st2 = st.clone();
    let (uid, did) = (u.user_id.clone(), u.device_id.clone());
    let seq = st
        .db
        .call(move |c| {
            let tx = c.transaction()?;
            let ctx = RevokeCtx {
                cipher: &st2.cipher,
                user_id: &uid,
                device_id: &did,
                now_ms: now,
            };
            revoke_device(&tx, &st2.revoke_hooks, &ctx)?;
            let seq: i64 =
                tx.query_row("SELECT seq FROM users WHERE id=?1", [&uid], |r| r.get(0))?;
            tx.commit()?;
            Ok(seq)
        })
        .await?;
    let _ = st.events.send(Event::RecordsChanged {
        user_id: u.user_id,
        seq,
        device_id: u.device_id,
    });
    Ok(StatusCode::NO_CONTENT)
}

async fn me(State(st): State<AppState>, u: AuthUser) -> Result<Json<Me>, ApiError> {
    st.db
        .call(move |c| {
            let me = c.query_row(
                "SELECT id, nick, email FROM users WHERE id=?1",
                [&u.user_id],
                |r| {
                    Ok(Me {
                        id: r.get(0)?,
                        nick: r.get(1)?,
                        email: r.get(2)?,
                    })
                },
            )?;
            Ok(Json(me))
        })
        .await
}

async fn set_nick(
    State(st): State<AppState>,
    u: AuthUser,
    Json(req): Json<NickRequest>,
) -> Result<Json<NickRequest>, ApiError> {
    let nick = req.nick.trim().to_string();
    if !mangadl_sync::valid_nick(&nick) {
        return Err(ApiError::new(
            StatusCode::UNPROCESSABLE_ENTITY,
            "bad_nick",
            NICK_RULES,
        ));
    }
    st.db
        .call(move |c| {
            let lower = nick.to_lowercase();
            let res = c.execute(
                "UPDATE users SET nick=?1, nick_lower=?2 WHERE id=?3",
                (&nick, &lower, &u.user_id),
            );
            match res {
                Ok(_) => Ok(Json(NickRequest { nick })),
                Err(rusqlite::Error::SqliteFailure(e, _))
                    if e.code == rusqlite::ErrorCode::ConstraintViolation =>
                {
                    Err(ApiError::new(
                        StatusCode::CONFLICT,
                        "nick_taken",
                        "этот ник уже занят",
                    ))
                }
                Err(e) => Err(e.into()),
            }
        })
        .await
}

#[derive(serde::Deserialize)]
struct NickQuery {
    nick: String,
}

/// Проверка ника на лету (онбординг): те же правила D20 и `nick_lower`;
/// свой текущий ник считается свободным.
async fn nick_available(
    State(st): State<AppState>,
    u: AuthUser,
    Query(q): Query<NickQuery>,
) -> Result<Json<NickAvailability>, ApiError> {
    let nick = q.nick.trim().to_string();
    if !mangadl_sync::valid_nick(&nick) {
        return Ok(Json(NickAvailability {
            available: false,
            reason: Some("bad_nick".into()),
        }));
    }
    st.db
        .call(move |c| {
            let owner: Option<String> = c
                .query_row(
                    "SELECT id FROM users WHERE nick_lower=?1",
                    [nick.to_lowercase()],
                    |r| r.get(0),
                )
                .optional()?;
            let available = owner.is_none_or(|id| id == u.user_id);
            Ok(Json(NickAvailability {
                available,
                reason: (!available).then(|| "nick_taken".into()),
            }))
        })
        .await
}
