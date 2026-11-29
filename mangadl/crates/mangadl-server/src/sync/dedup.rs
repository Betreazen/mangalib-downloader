//! Склейка дублей тайтлов (спека §4): алиас new_uid → old_uid и перенос записей.
use std::collections::BTreeMap;

use mangadl_sync::{Alias, Kind};
use rusqlite::{OptionalExtension, Transaction};
use serde_json::Value;

use super::store::{get, merge_one, next_seq};
use crate::crypto::TokenCipher;
use crate::error::ApiError;
use mangadl_sync::Record;

/// Длина цепочки алиасов, дальше которой не идём (защита от петли).
const MAX_ALIAS_HOPS: usize = 8;

/// Конечный uid по цепочке алиасов.
pub fn resolve(tx: &Transaction, user: &str, uid: &str) -> rusqlite::Result<String> {
    let mut cur = uid.to_string();
    for _ in 0..MAX_ALIAS_HOPS {
        let next: Option<String> = tx
            .query_row(
                "SELECT to_uid FROM aliases WHERE user_id=?1 AND from_uid=?2",
                (user, &cur),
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

pub fn aliases_since(tx: &Transaction, user: &str, cursor: i64) -> rusqlite::Result<Vec<Alias>> {
    let mut st = tx
        .prepare("SELECT from_uid, to_uid FROM aliases WHERE user_id=?1 AND seq>?2 ORDER BY seq")?;
    let rows = st.query_map((user, cursor), |r| {
        Ok(Alias {
            from: r.get(0)?,
            to: r.get(1)?,
        })
    })?;
    rows.collect()
}

fn sources(v: &Value) -> BTreeMap<String, String> {
    v.get("sources")
        .and_then(Value::as_object)
        .map(|o| {
            o.iter()
                .filter_map(|(k, v)| Some((k.clone(), v.as_str()?.to_string())))
                .collect()
        })
        .unwrap_or_default()
}

fn norm(v: &Value) -> &str {
    v.get("norm_title")
        .and_then(Value::as_str)
        .unwrap_or_default()
}

/// К какому известному тайтлу приклеить новый: общая пара (сайт, id), иначе
/// равный norm_title без конфликта сайтов (разные id одного сайта — разные тайтлы).
fn find_target(
    tx: &Transaction,
    cipher: &TokenCipher,
    user: &str,
    uid: &str,
    v: &Value,
) -> Result<Option<String>, ApiError> {
    let mine = sources(v);
    let scopes: Vec<String> = {
        let mut stmt = tx.prepare(
            "SELECT scope FROM records
             WHERE user_id=?1 AND kind='title' AND value IS NOT NULL AND scope<>?2",
        )?;
        let rows = stmt.query_map((user, uid), |r| r.get(0))?;
        rows.collect::<Result<_, _>>()?
    };
    let mut by_name = None;
    for scope in scopes {
        let Some(other) = get(tx, cipher, user, Kind::Title, &scope, "")?.and_then(|r| r.value)
        else {
            continue;
        };
        let theirs = sources(&other);
        if mine.iter().any(|(s, m)| theirs.get(s) == Some(m)) {
            return Ok(Some(scope));
        }
        let conflict = mine
            .iter()
            .any(|(s, m)| theirs.get(s).is_some_and(|t| t != m));
        if by_name.is_none() && !conflict && !norm(v).is_empty() && norm(v) == norm(&other) {
            by_name = Some(scope);
        }
    }
    Ok(by_name)
}

/// Новая запись `title` с ещё неизвестным uid: ищем дубль, при находке —
/// алиас и перенос записей. `true` — что-то изменилось.
pub fn on_title(
    tx: &Transaction,
    cipher: &TokenCipher,
    user: &str,
    r: &Record,
) -> Result<bool, ApiError> {
    let Some(v) = &r.value else { return Ok(false) };
    let known = get(tx, cipher, user, Kind::Title, &r.scope, "")?.is_some()
        || resolve(tx, user, &r.scope)? != r.scope;
    if known {
        return Ok(false);
    }
    let Some(target) = find_target(tx, cipher, user, &r.scope, v)? else {
        return Ok(false);
    };
    let seq = next_seq(tx, user)?;
    tx.execute(
        "INSERT INTO aliases(user_id, from_uid, to_uid, seq) VALUES (?1,?2,?3,?4)",
        (user, &r.scope, &target, seq),
    )?;
    // Перенос того, что уже лежит под новым uid (пришло раньше title).
    let keys: Vec<(String, String)> = {
        let mut stmt = tx.prepare("SELECT kind, key FROM records WHERE user_id=?1 AND scope=?2")?;
        let rows = stmt.query_map((user, &r.scope), |row| Ok((row.get(0)?, row.get(1)?)))?;
        rows.collect::<Result<_, _>>()?
    };
    for (k, key) in keys {
        let Some(kind) = Kind::parse(&k) else {
            continue;
        };
        if let Some(mut moved) = get(tx, cipher, user, kind, &r.scope, &key)? {
            moved.scope = target.clone();
            merge_one(tx, cipher, user, &moved)?;
        }
    }
    tx.execute(
        "DELETE FROM records WHERE user_id=?1 AND scope=?2",
        (user, &r.scope),
    )?;
    Ok(true)
}
