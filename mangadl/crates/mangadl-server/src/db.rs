//! Одно соединение SQLite под Mutex + spawn_blocking (спека §2: 10 пользователей).
//! Миграции — именованные шаги модулей (спека §16): S3/S4 добавляют свои,
//! не трогая чужих. Применённый шаг не редактируют — только новый с новым именем.
use std::path::Path;
use std::sync::{Arc, Mutex, MutexGuard};

use rusqlite::Connection;

use crate::error::ApiError;
use crate::modules::Module;

#[derive(Clone)]
pub struct Db(Arc<Mutex<Connection>>);

pub struct Migration {
    pub name: &'static str,
    pub sql: &'static str,
}

impl Db {
    pub fn open(path: &Path) -> rusqlite::Result<Db> {
        let conn = Connection::open(path)?;
        conn.execute_batch(
            "PRAGMA journal_mode=WAL; PRAGMA foreign_keys=ON; PRAGMA busy_timeout=5000;",
        )?;
        Ok(Db(Arc::new(Mutex::new(conn))))
    }

    pub fn open_in_memory() -> rusqlite::Result<Db> {
        let conn = Connection::open_in_memory()?;
        conn.execute_batch("PRAGMA foreign_keys=ON;")?;
        Ok(Db(Arc::new(Mutex::new(conn))))
    }

    /// Синхронный доступ: CLI и тесты. В async-коде — только [`Db::call`].
    pub fn lock(&self) -> MutexGuard<'_, Connection> {
        self.0.lock().unwrap_or_else(|p| p.into_inner())
    }

    /// Работа с БД из async-обработчика: в пуле блокирующих задач.
    pub async fn call<T: Send + 'static>(
        &self,
        f: impl FnOnce(&mut Connection) -> Result<T, ApiError> + Send + 'static,
    ) -> Result<T, ApiError> {
        let db = self.clone();
        tokio::task::spawn_blocking(move || f(&mut db.lock()))
            .await
            .map_err(ApiError::internal)?
    }
}

/// Применяет непримёненные шаги; возвращает `module/name` применённых.
/// Порядок: модули — как в списке, шаги — как в модуле. Шаг — своя транзакция.
pub fn migrate(conn: &mut Connection, modules: &[Module]) -> rusqlite::Result<Vec<String>> {
    conn.execute_batch(
        "CREATE TABLE IF NOT EXISTS _migrations(
            module TEXT NOT NULL, name TEXT NOT NULL, applied_at INTEGER NOT NULL,
            PRIMARY KEY(module, name));",
    )?;
    let mut applied = Vec::new();
    for m in modules {
        for step in m.migrations {
            let done: bool = conn.query_row(
                "SELECT EXISTS(SELECT 1 FROM _migrations WHERE module=?1 AND name=?2)",
                (m.name, step.name),
                |r| r.get(0),
            )?;
            if done {
                continue;
            }
            let tx = conn.transaction()?;
            tx.execute_batch(step.sql)?;
            tx.execute(
                "INSERT INTO _migrations(module, name, applied_at)
                 VALUES (?1, ?2, strftime('%s','now'))",
                (m.name, step.name),
            )?;
            tx.commit()?;
            applied.push(format!("{}/{}", m.name, step.name));
        }
    }
    Ok(applied)
}
