//! Аккаунт на устройстве: `<data>/accounts/<user_id>/account.db` (спека S1 §5).
//! Состояние тайтлов, истории, настройки и логины сайтов — записи
//! `mangadl_sync::Record`; локальная правка ложится в outbox, синк-клиент
//! (`client.rs`) отправляет его и сливает чужие записи.
pub mod client;
mod db;
pub mod devices; // S4
pub mod events;
pub mod history;
pub mod import_v2;
pub mod remote;
pub mod reports;
pub mod settings;
pub mod sim;
pub mod site_tokens;
pub mod state;
mod store;
pub mod tracker_hints;

use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicI64, Ordering};
use std::sync::{Mutex, MutexGuard};

use rusqlite::Connection;

#[derive(Debug, thiserror::Error)]
pub enum AccountError {
    #[error("БД аккаунта: {0}")]
    Db(#[from] rusqlite::Error),
    #[error("файлы аккаунта: {0}")]
    Io(#[from] std::io::Error),
    #[error("нет связи с сервером: {0}")]
    Http(String),
    #[error("{message}")]
    Server {
        status: u16,
        code: String,
        message: String,
    },
}

pub struct Account {
    conn: Mutex<Connection>,
    dir: PathBuf,
    device_id: String,
    clock_offset: AtomicI64,
}

impl Account {
    /// Открывает (или создаёт) БД аккаунта в `dir`; `device_id` — автор локальных записей.
    pub fn open(dir: &Path, device_id: &str) -> Result<Account, AccountError> {
        std::fs::create_dir_all(dir)?;
        let mut conn = Connection::open(dir.join("account.db"))?;
        conn.execute_batch("PRAGMA journal_mode=WAL;")?;
        db::migrate(&mut conn)?;
        let acc = Account {
            conn: Mutex::new(conn),
            dir: dir.into(),
            device_id: device_id.into(),
            clock_offset: AtomicI64::new(0),
        };
        // Вход ReadManga и т.п. — только на этом устройстве (ротация сессии).
        acc.adopt_device_local_tokens()?;
        Ok(acc)
    }

    pub fn device_id(&self) -> &str {
        &self.device_id
    }

    pub fn dir(&self) -> &Path {
        &self.dir
    }

    /// Поправка часов устройства к серверу (спека §14), мс.
    pub fn set_clock_offset(&self, ms: i64) {
        self.clock_offset.store(ms, Ordering::Relaxed)
    }

    pub fn now_ms(&self) -> i64 {
        chrono::Utc::now().timestamp_millis() + self.clock_offset.load(Ordering::Relaxed)
    }

    fn conn(&self) -> MutexGuard<'_, Connection> {
        self.conn.lock().unwrap_or_else(|p| p.into_inner())
    }
}
