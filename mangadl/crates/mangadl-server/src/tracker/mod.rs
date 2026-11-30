//! Серверный трекер (спека S3 §4, D15, D33): опрашивает сайты по tracked-тайтлам
//! всех пользователей — одна цель `(source_id, manga_id)` на всех подписчиков —
//! и раздаёт результат записями синка `kind = tracker`. Клиент по ним решает,
//! качать или уведомить (S4), и качает сам.
mod poll;
pub mod schedule;
pub mod targets;

use std::collections::BTreeMap;
use std::time::Duration;

use axum::extract::State;
use axum::routing::get;
use axum::{Json, Router};
use mangadl_core::source::MangaSource;
use serde::Serialize;

use crate::db::Migration;
use crate::error::ApiError;
use crate::modules::Module;
use crate::state::AppState;
use crate::AuthUser;

pub use poll::tick;

/// Фабрика источников: реестр в бою, фейки в тестах и симуляторе.
pub type MakeSource = dyn Fn(&str, Option<String>) -> Option<Box<dyn MangaSource>> + Send + Sync;

/// Пауза между тиками фоновой задачи; `MANGADL_TRACKER_TICK_MS` — для E2E.
pub const TICK: Duration = Duration::from_secs(30);

fn env_num(k: &str) -> Option<u64> {
    std::env::var(k).ok().and_then(|v| v.trim().parse().ok())
}

fn tick_every() -> Duration {
    env_num("MANGADL_TRACKER_TICK_MS").map_or(TICK, Duration::from_millis)
}

/// Настройки из ENV (спека §4.5).
#[derive(Clone, Copy, Debug)]
pub struct TrackerCfg {
    pub interval_ms: i64,
    /// Минимальная пауза между вызовами одного сайта.
    pub gap: Duration,
    /// Не больше стольких целей на сайт за тик.
    pub batch: usize,
}

impl Default for TrackerCfg {
    fn default() -> Self {
        Self {
            interval_ms: 120 * 60 * 1000,
            gap: Duration::from_millis(1000),
            batch: 30,
        }
    }
}

impl TrackerCfg {
    /// `MANGADL_TRACKER_INTERVAL_MS` (E2E) перекрывает `_INTERVAL_MIN`.
    pub fn from_env() -> Self {
        let d = Self::default();
        let interval_ms = env_num("MANGADL_TRACKER_INTERVAL_MS")
            .map(|ms| ms as i64)
            .or_else(|| env_num("MANGADL_TRACKER_INTERVAL_MIN").map(|m| m as i64 * 60_000))
            .unwrap_or(d.interval_ms);
        Self {
            interval_ms,
            gap: env_num("MANGADL_TRACKER_GAP_MS").map_or(d.gap, Duration::from_millis),
            batch: env_num("MANGADL_TRACKER_BATCH").map_or(d.batch, |b| b as usize),
        }
    }
}

const MIGRATIONS: &[Migration] = &[Migration {
    name: "001_tracker",
    sql: "
CREATE TABLE tracker_targets(
  source_id TEXT NOT NULL, manga_id TEXT NOT NULL,
  keys TEXT, next_at INTEGER NOT NULL,
  last_ok_at INTEGER, fails INTEGER NOT NULL DEFAULT 0, last_error TEXT,
  PRIMARY KEY(source_id, manga_id));
CREATE INDEX tracker_targets_next ON tracker_targets(next_at);
CREATE TABLE tracker_sites(
  source_id TEXT PRIMARY KEY, state TEXT NOT NULL,
  strikes INTEGER NOT NULL DEFAULT 0, until INTEGER,
  down_ms INTEGER NOT NULL DEFAULT 0,
  last_ok_at INTEGER, last_error TEXT);
",
}];

pub const MODULE: Module = Module {
    name: "tracker",
    migrations: MIGRATIONS,
    routes,
    start: Some(start),
    ..Module::EMPTY
};

fn routes() -> Router<AppState> {
    Router::new().route("/v1/tracker/status", get(status))
}

/// Фоновая задача `serve`. `MANGADL_TRACKER=0` — выключить.
fn start(st: AppState) {
    if std::env::var("MANGADL_TRACKER").is_ok_and(|v| v.trim() == "0") {
        tracing::info!("трекер выключен (MANGADL_TRACKER=0)");
        return;
    }
    let cfg = TrackerCfg::from_env();
    let every = tick_every();
    tracing::info!(?cfg, ?every, "трекер запущен");
    tokio::spawn(async move {
        let make =
            |id: &str, token: Option<String>| mangadl_core::registry::create_source(id, token);
        loop {
            tick(&st, &make, &cfg).await;
            tokio::time::sleep(every).await;
        }
    });
}

#[derive(Debug, Serialize, serde::Deserialize, PartialEq)]
pub struct SiteStatus {
    pub state: String,
    #[serde(skip_serializing_if = "Option::is_none", default)]
    pub until: Option<i64>,
    #[serde(skip_serializing_if = "Option::is_none", default)]
    pub last_ok_at: Option<i64>,
}

/// `GET /v1/tracker/status`: клиент по нему решает, какие сайты проверять сам.
#[derive(Debug, Serialize, serde::Deserialize, PartialEq)]
pub struct Status {
    pub interval_ms: i64,
    pub sites: BTreeMap<String, SiteStatus>,
}

fn read_status(conn: &rusqlite::Connection) -> rusqlite::Result<BTreeMap<String, SiteStatus>> {
    let mut stmt = conn.prepare("SELECT source_id, state, until, last_ok_at FROM tracker_sites")?;
    let rows = stmt.query_map([], |r| {
        let state: String = r.get(1)?;
        let until: Option<i64> = r.get(2)?;
        Ok((
            r.get::<_, String>(0)?,
            SiteStatus {
                until: until.filter(|_| state == "down"),
                state,
                last_ok_at: r.get(3)?,
            },
        ))
    })?;
    rows.collect()
}

async fn status(State(st): State<AppState>, _u: AuthUser) -> Result<Json<Status>, ApiError> {
    let sites = st.db.call(|c| Ok(read_status(c)?)).await?;
    Ok(Json(Status {
        interval_ms: TrackerCfg::from_env().interval_ms,
        sites,
    }))
}

/// `mangadl-server admin tracker` (D17, D33): здоровье сайтов и целей.
pub fn admin_report(conn: &rusqlite::Connection) -> rusqlite::Result<String> {
    let mut out = format!(
        "{:<12} {:<7} {:>6} {:>7}  ПОСЛЕДНЯЯ ОШИБКА\n",
        "САЙТ", "СОСТ.", "ЦЕЛЕЙ", "УПАЛО"
    );
    let mut stmt = conn.prepare(
        "SELECT t.source_id, COALESCE(s.state, 'ok'), COUNT(*), SUM(t.fails > 0),
                COALESCE(s.last_error, '')
         FROM tracker_targets t LEFT JOIN tracker_sites s ON s.source_id = t.source_id
         GROUP BY t.source_id ORDER BY t.source_id",
    )?;
    let rows = stmt.query_map([], |r| {
        Ok(format!(
            "{:<12} {:<7} {:>6} {:>7}  {}\n",
            r.get::<_, String>(0)?,
            r.get::<_, String>(1)?,
            r.get::<_, i64>(2)?,
            r.get::<_, i64>(3)?,
            r.get::<_, String>(4)?.chars().take(60).collect::<String>(),
        ))
    })?;
    for row in rows {
        out.push_str(&row?);
    }
    Ok(out)
}
