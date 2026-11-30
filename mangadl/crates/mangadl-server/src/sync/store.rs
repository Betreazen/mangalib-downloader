//! Хранилище записей сервера: LWW через `mangadl_sync::merge`, seq на пользователя.
//! Модули пишут записи только через [`write_as_server`] или [`merge_one`].
use std::collections::HashSet;

use mangadl_sync::{clamp_future, merge, Kind, Record, SyncRequest, SyncResponse, PULL_LIMIT};
use rusqlite::{OptionalExtension, Transaction};

use crate::crypto::TokenCipher;
use crate::error::ApiError;
use crate::state::{AppState, Event};

/// Автор записей, которые пишет сам сервер (трекер S3, хуки отзыва S4).
pub const SERVER_DEVICE: &str = "server";

pub fn next_seq(tx: &Transaction, user_id: &str) -> rusqlite::Result<i64> {
    tx.query_row(
        "UPDATE users SET seq=seq+1 WHERE id=?1 RETURNING seq",
        [user_id],
        |r| r.get(0),
    )
}

pub fn current_seq(tx: &Transaction, user_id: &str) -> rusqlite::Result<i64> {
    tx.query_row("SELECT seq FROM users WHERE id=?1", [user_id], |r| r.get(0))
}

fn decode(
    cipher: &TokenCipher,
    kind: Kind,
    value: Option<Vec<u8>>,
) -> Result<Option<serde_json::Value>, ApiError> {
    let Some(bytes) = value else { return Ok(None) };
    let plain = if kind == Kind::SiteToken {
        cipher.decrypt(&bytes)?
    } else {
        bytes
    };
    serde_json::from_slice(&plain)
        .map(Some)
        .map_err(ApiError::internal)
}

fn encode(cipher: &TokenCipher, r: &Record) -> Result<Option<Vec<u8>>, ApiError> {
    let Some(v) = &r.value else { return Ok(None) };
    let plain = serde_json::to_vec(v).map_err(ApiError::internal)?;
    if r.kind == Kind::SiteToken {
        cipher.encrypt(&plain).map(Some)
    } else {
        Ok(Some(plain))
    }
}

pub fn get(
    tx: &Transaction,
    cipher: &TokenCipher,
    user: &str,
    kind: Kind,
    scope: &str,
    key: &str,
) -> Result<Option<Record>, ApiError> {
    let row = tx
        .query_row(
            "SELECT value, updated_at, device FROM records
             WHERE user_id=?1 AND kind=?2 AND scope=?3 AND key=?4",
            (user, kind.as_str(), scope, key),
            |r| {
                Ok((
                    r.get::<_, Option<Vec<u8>>>(0)?,
                    r.get::<_, i64>(1)?,
                    r.get::<_, String>(2)?,
                ))
            },
        )
        .optional()?;
    let Some((v, updated_at, device)) = row else {
        return Ok(None);
    };
    Ok(Some(Record {
        kind,
        scope: scope.into(),
        key: key.into(),
        value: decode(cipher, kind, v)?,
        updated_at,
        device,
    }))
}

/// Записывает запись с новым seq (без проверки LWW — её делает вызывающий).
pub fn put(
    tx: &Transaction,
    cipher: &TokenCipher,
    user: &str,
    r: &Record,
) -> Result<i64, ApiError> {
    let seq = next_seq(tx, user)?;
    tx.execute(
        "INSERT OR REPLACE INTO records(user_id, kind, scope, key, value, updated_at, device, seq)
         VALUES (?1,?2,?3,?4,?5,?6,?7,?8)",
        (
            user,
            r.kind.as_str(),
            &r.scope,
            &r.key,
            encode(cipher, r)?,
            r.updated_at,
            &r.device,
            seq,
        ),
    )?;
    Ok(seq)
}

/// Слить одну запись; если хранимое изменилось — `(seq, что теперь хранится)`.
pub fn merge_one(
    tx: &Transaction,
    cipher: &TokenCipher,
    user: &str,
    r: &Record,
) -> Result<Option<(i64, Record)>, ApiError> {
    let cur = get(tx, cipher, user, r.kind, &r.scope, &r.key)?;
    match merge(cur.as_ref(), r) {
        Some(new) => Ok(Some((put(tx, cipher, user, &new)?, new))),
        None => Ok(None),
    }
}

/// Записи от имени сервера (трекер S3): LWW, seq, uid по алиасу, затем
/// `Event::RecordsChanged { device_id: "server" }`. `device` у записей
/// ставится в [`SERVER_DEVICE`]. Возвращает seq, если что-то изменилось.
pub async fn write_as_server(
    st: &AppState,
    user_id: &str,
    records: Vec<Record>,
) -> Result<Option<i64>, ApiError> {
    let st2 = st.clone();
    let user = user_id.to_string();
    let changed = st
        .db
        .call(move |c| {
            let tx = c.transaction()?;
            let mut changed = false;
            for mut r in records {
                r.device = SERVER_DEVICE.into();
                if r.kind.is_title_scoped() {
                    r.scope = super::dedup::resolve(&tx, &user, &r.scope)?;
                }
                changed |= merge_one(&tx, &st2.cipher, &user, &r)?.is_some();
            }
            let seq = current_seq(&tx, &user)?;
            tx.commit()?;
            Ok(changed.then_some(seq))
        })
        .await?;
    if let Some(seq) = changed {
        let _ = st.events.send(Event::RecordsChanged {
            user_id: user_id.into(),
            seq,
            device_id: SERVER_DEVICE.into(),
        });
    }
    Ok(changed)
}

type Row = (String, String, String, Option<Vec<u8>>, i64, String, i64);

fn pull_rows(
    tx: &Transaction,
    user: &str,
    cursor: i64,
    limit: usize,
) -> rusqlite::Result<Vec<Row>> {
    let mut stmt = tx.prepare(
        "SELECT kind, scope, key, value, updated_at, device, seq FROM records
         WHERE user_id=?1 AND seq>?2 ORDER BY seq LIMIT ?3",
    )?;
    let rows = stmt.query_map((user, cursor, limit as i64), |r| {
        Ok((
            r.get(0)?,
            r.get(1)?,
            r.get(2)?,
            r.get(3)?,
            r.get(4)?,
            r.get(5)?,
            r.get(6)?,
        ))
    })?;
    rows.collect()
}

/// Весь синк одного запроса (спека §6). Возвращает ответ и seq пользователя,
/// если что-то изменилось (для события).
pub fn apply_sync(
    tx: &Transaction,
    cipher: &TokenCipher,
    user: &str,
    req: SyncRequest,
    now: i64,
) -> Result<(SyncResponse, Option<i64>), ApiError> {
    // Серверные виды (трекер) клиент не пишет — молча отбрасываем.
    let mut push: Vec<Record> = req
        .push
        .into_iter()
        .filter(|r| !r.kind.is_server_only())
        .map(|r| clamp_future(r, now))
        .collect();
    // Сначала title: склейка дублей переписывает uid остальных записей запроса.
    push.sort_by_key(|r| r.kind != Kind::Title);
    // own — seq записей, сохранённых ровно в присланном виде: их клиенту не
    // возвращаем. Слитое сервером (объединение sources) уходит назад.
    let mut own: HashSet<i64> = HashSet::new();
    let mut changed = false;
    for mut r in push {
        if r.kind.is_title_scoped() {
            if r.kind == Kind::Title {
                changed |= super::dedup::on_title(tx, cipher, user, &r)?;
            }
            r.scope = super::dedup::resolve(tx, user, &r.scope)?;
        }
        if let Some((seq, stored)) = merge_one(tx, cipher, user, &r)? {
            changed = true;
            if stored == r {
                own.insert(seq);
            }
        }
    }
    let top = current_seq(tx, user)?;
    let mut pull = Vec::new();
    let mut last = req.cursor;
    let mut more = false;
    for (k, scope, key, v, updated_at, device, seq) in
        pull_rows(tx, user, req.cursor, PULL_LIMIT + own.len() + 1)?
    {
        if own.contains(&seq) {
            continue;
        }
        if pull.len() == PULL_LIMIT {
            more = true;
            break;
        }
        let kind = Kind::parse(&k).ok_or_else(|| ApiError::internal(format!("kind {k}")))?;
        pull.push(Record {
            kind,
            scope,
            key,
            value: decode(cipher, kind, v)?,
            updated_at,
            device,
        });
        last = seq;
    }
    // ponytail: при `more` записи этого запроса с бо́льшим seq придут эхом на
    // следующей странице — безвредно, LWW идемпотентен.
    let cursor = if more { last } else { top };
    let aliases = super::dedup::aliases_since(tx, user, req.cursor)?;
    let resp = SyncResponse {
        cursor,
        pull,
        more,
        aliases,
        nick: None, // ставит обработчик /v1/sync
    };
    Ok((resp, changed.then_some(top)))
}
