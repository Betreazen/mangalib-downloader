//! Записи, outbox, алиасы и meta локальной БД (спека §5, §16).
use mangadl_sync::{merge, Alias, Kind, Record};
use rusqlite::{Connection, OptionalExtension};
use serde_json::Value;

use crate::{Account, AccountError};

type R<T> = Result<T, AccountError>;

const COLS: &str = "kind, scope, key, value, updated_at, device";
const MAX_ALIAS_HOPS: usize = 8;

fn parse_value(v: Option<String>) -> Option<Value> {
    v.and_then(|s| serde_json::from_str(&s).ok())
}

fn read(c: &Connection, kind: Kind, scope: &str, key: &str) -> rusqlite::Result<Option<Record>> {
    c.query_row(
        "SELECT value, updated_at, device FROM records WHERE kind=?1 AND scope=?2 AND key=?3",
        (kind.as_str(), scope, key),
        |r| {
            Ok(Record {
                kind,
                scope: scope.into(),
                key: key.into(),
                value: parse_value(r.get(0)?),
                updated_at: r.get(1)?,
                device: r.get(2)?,
            })
        },
    )
    .optional()
}

fn write(c: &Connection, r: &Record, to_outbox: bool) -> rusqlite::Result<()> {
    c.execute(
        "INSERT OR REPLACE INTO records(kind, scope, key, value, updated_at, device)
         VALUES (?1,?2,?3,?4,?5,?6)",
        (
            r.kind.as_str(),
            &r.scope,
            &r.key,
            r.value.as_ref().map(Value::to_string),
            r.updated_at,
            &r.device,
        ),
    )?;
    if to_outbox {
        c.execute(
            "INSERT OR IGNORE INTO outbox(kind, scope, key) VALUES (?1,?2,?3)",
            (r.kind.as_str(), &r.scope, &r.key),
        )?;
    }
    Ok(())
}

fn rows(c: &Connection, sql: &str, p: impl rusqlite::Params) -> rusqlite::Result<Vec<Record>> {
    let mut s = c.prepare(sql)?;
    let it = s.query_map(p, |r| {
        let k: String = r.get(0)?;
        Ok((k, r.get(1)?, r.get(2)?, r.get(3)?, r.get(4)?, r.get(5)?))
    })?;
    let mut out = Vec::new();
    for row in it {
        let (k, scope, key, v, updated_at, device): (
            String,
            String,
            String,
            Option<String>,
            i64,
            String,
        ) = row?;
        // Вид из будущей версии клиента — пропускаем, а не падаем.
        let Some(kind) = Kind::parse(&k) else {
            continue;
        };
        out.push(Record {
            kind,
            scope,
            key,
            value: parse_value(v),
            updated_at,
            device,
        });
    }
    Ok(out)
}

fn resolve(c: &Connection, uid: &str) -> rusqlite::Result<String> {
    let mut cur = uid.to_string();
    for _ in 0..MAX_ALIAS_HOPS {
        let next: Option<String> = c
            .query_row(
                "SELECT to_uid FROM aliases WHERE from_uid=?1",
                [&cur],
                |r| r.get(0),
            )
            .optional()?;
        match next {
            Some(n) => cur = n,
            None => break,
        }
    }
    Ok(cur)
}

fn scope_for(c: &Connection, kind: Kind, scope: &str) -> rusqlite::Result<String> {
    if kind.is_title_scoped() {
        resolve(c, scope)
    } else {
        Ok(scope.to_string())
    }
}

impl Account {
    /// Правка пользователя на этом устройстве: время ставим сами —
    /// `max(now, текущее + 1)`, поэтому локальная правка всегда новее
    /// локального (спека §16). То же значение — no-op (`false`).
    pub fn put_local(&self, kind: Kind, scope: &str, key: &str, value: Option<Value>) -> R<bool> {
        let c = self.conn();
        let scope = scope_for(&c, kind, scope)?;
        let cur = read(&c, kind, &scope, key)?;
        if cur.as_ref().is_some_and(|r| r.value == value) {
            return Ok(false);
        }
        let floor = cur.as_ref().map_or(i64::MIN, |r| r.updated_at + 1);
        let r = Record {
            kind,
            scope,
            key: key.into(),
            value,
            updated_at: self.now_ms().max(floor),
            device: self.device_id.clone(),
        };
        let new = merge(cur.as_ref(), &r).unwrap_or(r);
        write(&c, &new, true)?;
        Ok(true)
    }

    /// Чужая или импортированная запись: чистый LWW с её временем.
    pub fn merge_in(&self, r: &Record, to_outbox: bool) -> R<bool> {
        let c = self.conn();
        let mut r = r.clone();
        r.scope = scope_for(&c, r.kind, &r.scope)?;
        let cur = read(&c, r.kind, &r.scope, &r.key)?;
        match merge(cur.as_ref(), &r) {
            Some(new) => {
                write(&c, &new, to_outbox)?;
                Ok(true)
            }
            None => Ok(false),
        }
    }

    pub fn get(&self, kind: Kind, scope: &str, key: &str) -> R<Option<Record>> {
        let c = self.conn();
        let scope = scope_for(&c, kind, scope)?;
        Ok(read(&c, kind, &scope, key)?)
    }

    /// Все записи тайтла (uid по алиасу).
    pub fn scope_records(&self, scope: &str) -> R<Vec<Record>> {
        let c = self.conn();
        let scope = resolve(&c, scope)?;
        let sql = format!("SELECT {COLS} FROM records WHERE scope=?1 ORDER BY kind, key");
        Ok(rows(&c, &sql, [scope])?)
    }

    pub fn list(&self, kind: Kind) -> R<Vec<Record>> {
        let sql = format!("SELECT {COLS} FROM records WHERE kind=?1 ORDER BY scope, key");
        Ok(rows(&self.conn(), &sql, [kind.as_str()])?)
    }

    /// Все записи (сравнение в симуляторе сходимости).
    pub fn all_records(&self) -> R<Vec<Record>> {
        let sql = format!("SELECT {COLS} FROM records ORDER BY kind, scope, key");
        Ok(rows(&self.conn(), &sql, [])?)
    }

    pub fn pending(&self) -> R<usize> {
        let n: i64 = self
            .conn()
            .query_row("SELECT COUNT(*) FROM outbox", [], |r| r.get(0))?;
        Ok(n as usize)
    }

    pub fn take_outbox(&self, limit: usize) -> R<Vec<Record>> {
        let sql = "SELECT r.kind, r.scope, r.key, r.value, r.updated_at, r.device
                   FROM outbox o JOIN records r USING(kind, scope, key) LIMIT ?1";
        Ok(rows(&self.conn(), sql, [limit as i64])?)
    }

    /// Снять отправленное, если запись с тех пор не менялась.
    pub fn ack_outbox(&self, sent: &[Record]) -> R<()> {
        let mut c = self.conn();
        let tx = c.transaction()?;
        for s in sent {
            if read(&tx, s.kind, &s.scope, &s.key)?.as_ref() == Some(s) {
                tx.execute(
                    "DELETE FROM outbox WHERE kind=?1 AND scope=?2 AND key=?3",
                    (s.kind.as_str(), &s.scope, &s.key),
                )?;
            }
        }
        tx.commit()?;
        Ok(())
    }

    pub fn resolve_uid(&self, uid: &str) -> R<String> {
        Ok(resolve(&self.conn(), uid)?)
    }

    /// Алиасы с сервера: записи переезжают на новый uid. В outbox — безвредный
    /// повтор: сервер сам перенёс свои копии, LWW идемпотентен.
    pub fn apply_aliases(&self, aliases: &[Alias]) -> R<()> {
        for al in aliases {
            let moved = {
                let c = self.conn();
                c.execute(
                    "INSERT OR REPLACE INTO aliases(from_uid, to_uid) VALUES (?1, ?2)",
                    (&al.from, &al.to),
                )?;
                let sql = format!("SELECT {COLS} FROM records WHERE scope=?1");
                let recs = rows(&c, &sql, [&al.from])?;
                let title_scoped: Vec<Record> = recs
                    .into_iter()
                    .filter(|r| r.kind.is_title_scoped())
                    .collect();
                for r in &title_scoped {
                    c.execute(
                        "DELETE FROM records WHERE kind=?1 AND scope=?2 AND key=?3",
                        (r.kind.as_str(), &r.scope, &r.key),
                    )?;
                    c.execute(
                        "DELETE FROM outbox WHERE kind=?1 AND scope=?2 AND key=?3",
                        (r.kind.as_str(), &r.scope, &r.key),
                    )?;
                }
                title_scoped
            };
            for r in moved {
                self.merge_in(&r, true)?;
            }
        }
        Ok(())
    }

    pub fn meta_get(&self, key: &str) -> R<Option<String>> {
        Ok(self
            .conn()
            .query_row("SELECT value FROM meta WHERE key=?1", [key], |r| r.get(0))
            .optional()?)
    }

    pub fn meta_set(&self, key: &str, value: &str) -> R<()> {
        self.conn().execute(
            "INSERT OR REPLACE INTO meta(key, value) VALUES (?1, ?2)",
            (key, value),
        )?;
        Ok(())
    }

    pub fn meta_del(&self, key: &str) -> R<()> {
        self.conn()
            .execute("DELETE FROM meta WHERE key=?1", [key])?;
        Ok(())
    }
}
