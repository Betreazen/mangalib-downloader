//! Отчёты о сбоях (D38): агрегаты без токенов, URL и текстов; хранятся 30 дней.
use axum::{extract::State, http::StatusCode, routing::post, Json, Router};
use mangadl_sync::ReportsRequest;

use crate::db::Migration;
use crate::error::ApiError;
use crate::modules::Module;
use crate::state::AppState;
use crate::AuthUser;

const MIGRATIONS: &[Migration] = &[Migration {
    name: "001_reports",
    sql: "CREATE TABLE reports(
  user_id TEXT NOT NULL, day INTEGER NOT NULL, app_version TEXT NOT NULL,
  source_id TEXT NOT NULL, step TEXT NOT NULL, kind TEXT NOT NULL, count INTEGER NOT NULL,
  PRIMARY KEY(user_id, day, app_version, source_id, step, kind));",
}];

pub const MODULE: Module = Module {
    name: "reports",
    migrations: MIGRATIONS,
    routes,
    start: Some(start),
    ..Module::EMPTY
};

const KEEP_DAYS: i64 = 30;
const DAY_MS: i64 = 86_400_000;
/// Строк за один запрос — больше клиенту присылать незачем.
const MAX_ITEMS: usize = 500;

pub fn day(now_ms: i64) -> i64 {
    now_ms / DAY_MS
}

pub fn purge(conn: &rusqlite::Connection, now_ms: i64) -> rusqlite::Result<usize> {
    conn.execute(
        "DELETE FROM reports WHERE day < ?1",
        [day(now_ms) - KEEP_DAYS],
    )
}

fn routes() -> Router<AppState> {
    Router::new().route("/v1/reports", post(add))
}

async fn add(
    State(st): State<AppState>,
    u: AuthUser,
    Json(req): Json<ReportsRequest>,
) -> Result<StatusCode, ApiError> {
    let d = day(st.now_ms());
    st.db
        .call(move |c| {
            let tx = c.transaction()?;
            for it in req.items.iter().take(MAX_ITEMS) {
                tx.execute(
                    "INSERT INTO reports(user_id, day, app_version, source_id, step, kind, count)
                     VALUES (?1,?2,?3,?4,?5,?6,?7)
                     ON CONFLICT DO UPDATE SET count = count + excluded.count",
                    (
                        &u.user_id,
                        d,
                        &it.app_version,
                        it.source_id.as_deref().unwrap_or(""),
                        &it.step,
                        &it.kind,
                        it.count,
                    ),
                )?;
            }
            tx.commit()?;
            Ok(StatusCode::NO_CONTENT)
        })
        .await
}

/// Раз в сутки чистит отчёты старше 30 дней.
fn start(st: AppState) {
    tokio::spawn(async move {
        loop {
            let now = st.now_ms();
            if let Err(e) = st.db.call(move |c| Ok(purge(c, now)?)).await {
                tracing::warn!(error = e.message, "чистка отчётов");
            }
            tokio::time::sleep(std::time::Duration::from_secs(86_400)).await;
        }
    });
}
