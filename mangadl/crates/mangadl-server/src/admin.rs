//! Админ-операции прямо над БД (CLI `mangadl-server admin`, спека §12).
use std::path::{Path, PathBuf};

use rusqlite::{Connection, OptionalExtension};

use crate::crypto::TokenCipher;

/// Сессия устройства, выданная в обход Google (dev-session, testkit).
pub struct Session {
    pub user_id: String,
    pub device_id: String,
    pub token: String,
}

pub fn allow(conn: &Connection, email: &str) -> rusqlite::Result<()> {
    conn.execute(
        "INSERT OR IGNORE INTO allowed_emails(email) VALUES (?1)",
        [email.trim().to_lowercase()],
    )
    .map(|_| ())
}

pub fn deny(conn: &Connection, email: &str) -> rusqlite::Result<()> {
    conn.execute(
        "DELETE FROM allowed_emails WHERE email=?1",
        [email.trim().to_lowercase()],
    )
    .map(|_| ())
}

/// Пользователь по email (создаётся и допускается при отсутствии) + новое
/// устройство + сессия. Для ручных прогонов, симуляторов и тестов; в HTTP не
/// открыт, в CLI — только при `MANGADL_DEV=1`.
pub fn dev_session(
    conn: &Connection,
    email: &str,
    device: &str,
    now: i64,
) -> rusqlite::Result<Session> {
    let email = email.trim().to_lowercase();
    allow(conn, &email)?;
    let existing: Option<String> = conn
        .query_row("SELECT id FROM users WHERE email=?1", [&email], |r| {
            r.get(0)
        })
        .optional()?;
    let user_id = match existing {
        Some(id) => id,
        None => {
            let id = uuid::Uuid::now_v7().to_string();
            conn.execute(
                "INSERT INTO users(id, google_sub, email, created_at) VALUES (?1, ?2, ?3, ?4)",
                (&id, format!("dev:{email}"), &email, now),
            )?;
            id
        }
    };
    let device_id = uuid::Uuid::now_v7().to_string();
    conn.execute(
        "INSERT INTO devices(id, user_id, name, platform, created_at, last_seen)
         VALUES (?1, ?2, ?3, 'dev', ?4, ?4)",
        (&device_id, &user_id, device, now),
    )?;
    let token = crate::auth::create_session(conn, &user_id, &device_id, now)?;
    Ok(Session {
        user_id,
        device_id,
        token,
    })
}

fn user_by_nick(conn: &Connection, nick: &str) -> Result<String, String> {
    conn.query_row(
        "SELECT id FROM users WHERE nick_lower=?1",
        [nick.to_lowercase()],
        |r| r.get(0),
    )
    .map_err(|_| format!("нет пользователя с ником {nick}"))
}

/// Мастер-токен сайта берётся у пользователя с ником `nick` (D32).
pub fn master_set(conn: &Connection, source: &str, nick: &str) -> Result<(), String> {
    if !mangadl_sync::MASTER_SOURCES.contains(&source) {
        return Err(format!(
            "мастер разрешён только для: {}",
            mangadl_sync::MASTER_SOURCES.join(", ")
        ));
    }
    let user = user_by_nick(conn, nick)?;
    conn.execute(
        "INSERT OR REPLACE INTO master(source_id, from_user) VALUES (?1, ?2)",
        (source, user),
    )
    .map(|_| ())
    .map_err(|e| e.to_string())
}

pub fn master_rm(conn: &Connection, source: &str) -> rusqlite::Result<()> {
    conn.execute("DELETE FROM master WHERE source_id=?1", [source])
        .map(|_| ())
}

pub struct UserRow {
    pub nick: Option<String>,
    pub email: String,
    pub devices: usize,
    pub last_seen: Option<i64>,
}

pub fn users(conn: &Connection) -> rusqlite::Result<Vec<UserRow>> {
    let mut s = conn.prepare(
        "SELECT u.nick, u.email, COUNT(d.id), MAX(d.last_seen) FROM users u
         LEFT JOIN devices d ON d.user_id=u.id GROUP BY u.id ORDER BY u.email",
    )?;
    let rows = s.query_map([], |r| {
        Ok(UserRow {
            nick: r.get(0)?,
            email: r.get(1)?,
            devices: r.get::<_, i64>(2)? as usize,
            last_seen: r.get(3)?,
        })
    })?;
    rows.collect()
}

/// Отзыв тем же путём, что и logout: сессии + хуки модулей (S4 5.2).
/// `cipher` у CLI — из MANGADL_TOKEN_KEY или нулевой: хуки site_token не пишут.
pub fn revoke(
    conn: &mut Connection,
    cipher: &TokenCipher,
    device_id: &str,
    now_ms: i64,
) -> Result<(), String> {
    let user_id: String = conn
        .query_row(
            "SELECT user_id FROM devices WHERE id=?1",
            [device_id],
            |r| r.get(0),
        )
        .map_err(|_| format!("нет устройства {device_id}"))?;
    let tx = conn.transaction().map_err(|e| e.to_string())?;
    let ctx = crate::auth::RevokeCtx {
        cipher,
        user_id: &user_id,
        device_id,
        now_ms,
    };
    let hooks = crate::auth::hooks_of(&crate::modules::modules());
    crate::auth::revoke_device(&tx, &hooks, &ctx).map_err(|e| e.message)?;
    tx.commit().map_err(|e| e.to_string())
}

pub fn revoke_user(
    conn: &mut Connection,
    cipher: &TokenCipher,
    nick: &str,
    now_ms: i64,
) -> Result<usize, String> {
    let id = user_by_nick(conn, nick)?;
    let devices: Vec<String> = {
        let mut s = conn
            .prepare("SELECT id FROM devices WHERE user_id=?1")
            .map_err(|e| e.to_string())?;
        let rows = s
            .query_map([&id], |r| r.get(0))
            .map_err(|e| e.to_string())?;
        rows.collect::<Result<_, _>>().map_err(|e| e.to_string())?
    };
    for d in &devices {
        revoke(conn, cipher, d, now_ms)?;
    }
    Ok(devices.len())
}

/// D21: удаление аккаунта — только админом. Каскадом уходят устройства,
/// сессии, записи, алиасы и мастер; агрегатные отчёты остаются.
pub fn delete_user(conn: &Connection, nick: &str) -> Result<(), String> {
    let id = user_by_nick(conn, nick)?;
    conn.execute("DELETE FROM users WHERE id=?1", [id])
        .map(|_| ())
        .map_err(|e| e.to_string())
}

pub fn set_min_client(conn: &Connection, ver: &str) -> rusqlite::Result<()> {
    conn.execute(
        "INSERT OR REPLACE INTO server_meta(key, value) VALUES ('min_client', ?1)",
        [ver],
    )
    .map(|_| ())
}

/// Сбои по сайтам за последние `days` дней, по убыванию.
pub fn health(
    conn: &Connection,
    days: i64,
    now_ms: i64,
) -> rusqlite::Result<Vec<(String, String, String, i64)>> {
    let mut s = conn.prepare(
        "SELECT source_id, step, kind, SUM(count) FROM reports WHERE day >= ?1
         GROUP BY source_id, step, kind ORDER BY SUM(count) DESC",
    )?;
    let from = crate::reports::day(now_ms) - days + 1;
    let rows = s.query_map([from], |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?, r.get(3)?)))?;
    rows.collect()
}

pub fn gen_key() -> String {
    use base64::Engine;
    base64::engine::general_purpose::STANDARD.encode(rand::random::<[u8; 32]>())
}

/// `VACUUM INTO <dir>/mangadl-YYYYMMDD-HHMMSS.db`, оставляет `keep` новейших.
pub fn backup(
    conn: &Connection,
    dir: &Path,
    keep: usize,
    now: chrono::DateTime<chrono::Utc>,
) -> Result<PathBuf, String> {
    std::fs::create_dir_all(dir).map_err(|e| format!("папка бэкапов: {e}"))?;
    let path = dir.join(format!("mangadl-{}.db", now.format("%Y%m%d-%H%M%S")));
    conn.execute("VACUUM INTO ?1", [path.to_string_lossy()])
        .map_err(|e| format!("VACUUM INTO: {e}"))?;
    let mut files: Vec<PathBuf> = std::fs::read_dir(dir)
        .map_err(|e| e.to_string())?
        .flatten()
        .map(|e| e.path())
        .filter(|p| {
            p.file_name()
                .and_then(|n| n.to_str())
                .is_some_and(|n| n.starts_with("mangadl-") && n.ends_with(".db"))
        })
        .collect();
    files.sort();
    for old in files.iter().rev().skip(keep) {
        let _ = std::fs::remove_file(old);
    }
    Ok(path)
}
