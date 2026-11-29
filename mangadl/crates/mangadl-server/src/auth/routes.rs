//! /v1/me (каркас); вход через Google, logout и ник — задачи 4–5 (спека §6–§8).
use axum::{extract::State, routing::get, Json, Router};
use mangadl_sync::Me;

use crate::auth::AuthUser;
use crate::error::ApiError;
use crate::modules::Module;
use crate::state::AppState;

pub const MODULE: Module = Module {
    name: "auth",
    routes,
    ..Module::EMPTY
};

fn routes() -> Router<AppState> {
    Router::new().route("/v1/me", get(me))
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
