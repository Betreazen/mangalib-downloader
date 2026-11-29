//! Схема account.db (спека §5). Владелец один — миграции по PRAGMA user_version.
use rusqlite::Connection;

const STEPS: &[&str] = &["
CREATE TABLE records(
  kind TEXT NOT NULL, scope TEXT NOT NULL, key TEXT NOT NULL,
  value TEXT, updated_at INTEGER NOT NULL, device TEXT NOT NULL,
  PRIMARY KEY(kind, scope, key));
CREATE TABLE outbox(
  kind TEXT NOT NULL, scope TEXT NOT NULL, key TEXT NOT NULL,
  PRIMARY KEY(kind, scope, key));
CREATE TABLE aliases(from_uid TEXT PRIMARY KEY, to_uid TEXT NOT NULL);
CREATE TABLE meta(key TEXT PRIMARY KEY, value TEXT NOT NULL);
"];

pub fn migrate(conn: &mut Connection) -> rusqlite::Result<()> {
    let v: usize = conn.query_row("PRAGMA user_version", [], |r| r.get(0))?;
    for (i, sql) in STEPS.iter().enumerate().skip(v) {
        let tx = conn.transaction()?;
        tx.execute_batch(sql)?;
        tx.pragma_update(None, "user_version", i + 1)?;
        tx.commit()?;
    }
    Ok(())
}
