//! Админ-операции прямо над БД (CLI `mangadl-server admin`, спека §12).
use rusqlite::{Connection, OptionalExtension};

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
