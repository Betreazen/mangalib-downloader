//! Цели трекера и подписчики (спека S3 §4.1): всё считается из записей синка
//! на каждом тике — второй копии «кто что отслеживает» нет.
use std::collections::{BTreeMap, HashMap, HashSet};

use mangadl_sync::{Kind, Record};
use rusqlite::Connection;
use serde_json::{json, Value};

use crate::error::ApiError;
use crate::state::{AppState, Event};

/// Автор записей трекера в синке.
pub const SERVER_DEVICE: &str = "server";
/// Не больше стольких ключей в `new` записи `tracker`.
pub const NEW_KEYS_MAX: usize = 50;

/// Цель = тайтл на сайте.
pub type TargetKey = (String, String);

/// Подписчик цели: пользователь и uid его тайтла.
#[derive(Clone, Debug, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub struct Sub {
    pub user_id: String,
    pub uid: String,
}

/// `(source_id, manga_id)` → подписчики: tracked = true и пара в `sources` записи `title`.
pub fn subscriptions(conn: &Connection) -> rusqlite::Result<BTreeMap<TargetKey, Vec<Sub>>> {
    let mut stmt = conn.prepare(
        "SELECT t.user_id, t.scope, CAST(ti.value AS TEXT)
         FROM records t JOIN records ti
           ON ti.user_id=t.user_id AND ti.kind='title' AND ti.scope=t.scope AND ti.key=''
         WHERE t.kind='tracked' AND t.key='' AND CAST(t.value AS TEXT)='true'
           AND ti.value IS NOT NULL",
    )?;
    let rows = stmt.query_map([], |r| {
        Ok((
            r.get::<_, String>(0)?,
            r.get::<_, String>(1)?,
            r.get::<_, String>(2)?,
        ))
    })?;
    let mut out: BTreeMap<TargetKey, Vec<Sub>> = BTreeMap::new();
    for row in rows {
        let (user_id, uid, title) = row?;
        let Ok(v) = serde_json::from_str::<Value>(&title) else {
            continue;
        };
        let Some(sources) = v.get("sources").and_then(Value::as_object) else {
            continue;
        };
        for (sid, mid) in sources {
            let Some(mid) = mid.as_str().filter(|m| !m.is_empty()) else {
                continue;
            };
            out.entry((sid.clone(), mid.to_string()))
                .or_default()
                .push(Sub {
                    user_id: user_id.clone(),
                    uid: uid.clone(),
                });
        }
    }
    Ok(out)
}

/// Живые (не tombstone) записи `tracker`: `(user, uid, source_id)` → значение.
pub fn tracker_records(
    conn: &Connection,
) -> rusqlite::Result<HashMap<(String, String, String), Value>> {
    let mut stmt = conn.prepare(
        "SELECT user_id, scope, key, CAST(value AS TEXT) FROM records
         WHERE kind='tracker' AND value IS NOT NULL",
    )?;
    let rows = stmt.query_map([], |r| {
        Ok((
            (
                r.get::<_, String>(0)?,
                r.get::<_, String>(1)?,
                r.get::<_, String>(2)?,
            ),
            r.get::<_, String>(3)?,
        ))
    })?;
    let mut out = HashMap::new();
    for row in rows {
        let (k, text) = row?;
        if let Ok(v) = serde_json::from_str(&text) {
            out.insert(k, v);
        }
    }
    Ok(out)
}

/// Значение записи `tracker` (спека §3.1).
pub fn tracker_value(manga_id: &str, keys: &[String], new: &[String], changed_at: i64) -> Value {
    let tail = new.len().saturating_sub(NEW_KEYS_MAX);
    json!({
        "manga_id": manga_id,
        "count": keys.len(),
        "last": keys.last(),
        "new": &new[tail..],
        "changed_at": changed_at,
    })
}

pub fn tracker_record(uid: &str, source_id: &str, value: Option<Value>, now: i64) -> Record {
    Record {
        kind: Kind::Tracker,
        scope: uid.into(),
        key: source_id.into(),
        value,
        updated_at: now,
        device: SERVER_DEVICE.into(),
    }
}

/// Привести `tracker_targets` к подпискам: новые цели с размазанным первым
/// опросом, цели без подписчиков — удалить. Возвращает ключи глав известных
/// целей (`None` — ещё не опрашивали).
pub fn sync_targets(
    conn: &Connection,
    subs: &BTreeMap<TargetKey, Vec<Sub>>,
    now: i64,
    interval_ms: i64,
) -> rusqlite::Result<HashMap<TargetKey, Option<Vec<String>>>> {
    let mut known: HashMap<TargetKey, Option<Vec<String>>> = HashMap::new();
    {
        let mut stmt = conn.prepare("SELECT source_id, manga_id, keys FROM tracker_targets")?;
        let rows = stmt.query_map([], |r| {
            Ok((
                (r.get::<_, String>(0)?, r.get::<_, String>(1)?),
                r.get::<_, Option<String>>(2)?,
            ))
        })?;
        for row in rows {
            let (k, keys) = row?;
            known.insert(k, keys.and_then(|s| serde_json::from_str(&s).ok()));
        }
    }
    for gone in known.keys().filter(|k| !subs.contains_key(*k)) {
        conn.execute(
            "DELETE FROM tracker_targets WHERE source_id=?1 AND manga_id=?2",
            (&gone.0, &gone.1),
        )?;
    }
    known.retain(|k, _| subs.contains_key(k));
    let missing: Vec<TargetKey> = subs
        .keys()
        .filter(|k| !known.contains_key(*k))
        .cloned()
        .collect();
    for k in missing {
        let at = super::schedule::first_poll_at(now, interval_ms, rand::random());
        conn.execute(
            "INSERT INTO tracker_targets(source_id, manga_id, next_at) VALUES (?1, ?2, ?3)",
            (&k.0, &k.1, at),
        )?;
        known.insert(k, None);
    }
    Ok(known)
}

/// Что дописать в синк после пересборки: tombstones отписавшимся, базовую
/// запись (без `new`) новым подписчикам уже опрошенной цели.
pub fn reconcile(
    subs: &BTreeMap<TargetKey, Vec<Sub>>,
    keys: &HashMap<TargetKey, Option<Vec<String>>>,
    live: &HashMap<(String, String, String), Value>,
    now: i64,
) -> BTreeMap<String, Vec<Record>> {
    let mut writes: BTreeMap<String, Vec<Record>> = BTreeMap::new();
    let mut wanted: HashSet<(String, String, String)> = HashSet::new();
    for ((sid, mid), list) in subs {
        for s in list {
            let k = (s.user_id.clone(), s.uid.clone(), sid.clone());
            let fresh = !live.contains_key(&k);
            wanted.insert(k);
            if let (true, Some(Some(known))) = (fresh, keys.get(&(sid.clone(), mid.clone()))) {
                let v = tracker_value(mid, known, &[], now);
                writes
                    .entry(s.user_id.clone())
                    .or_default()
                    .push(tracker_record(&s.uid, sid, Some(v), now));
            }
        }
    }
    for (user, uid, sid) in live.keys().filter(|k| !wanted.contains(*k)) {
        writes
            .entry(user.clone())
            .or_default()
            .push(tracker_record(uid, sid, None, now));
    }
    writes
}

/// ВРЕМЕННО, до `sync::store::write_as_server` S1 (задача 6, та же сигнатура):
/// записи от сервера с новым seq + `Event::RecordsChanged { device_id: "server" }`.
/// LWW не нужен — сервер пишет «сейчас», и это всегда новее. После слияния
/// S1 заменить вызовы на `crate::sync::store::write_as_server` и удалить.
pub async fn write_as_server(
    st: &AppState,
    user_id: &str,
    recs: Vec<Record>,
) -> Result<Option<i64>, ApiError> {
    if recs.is_empty() {
        return Ok(None);
    }
    let user = user_id.to_string();
    let seq = st
        .db
        .call(move |c| {
            let tx = c.transaction()?;
            let mut last = None;
            for r in &recs {
                let seq: i64 = tx.query_row(
                    "UPDATE users SET seq=seq+1 WHERE id=?1 RETURNING seq",
                    [&user],
                    |row| row.get(0),
                )?;
                let blob = r
                    .value
                    .as_ref()
                    .map(|v| serde_json::to_vec(v).map_err(ApiError::internal))
                    .transpose()?;
                tx.execute(
                    "INSERT OR REPLACE INTO records(user_id, kind, scope, key, value, updated_at, device, seq)
                     VALUES (?1,?2,?3,?4,?5,?6,?7,?8)",
                    (&user, r.kind.as_str(), &r.scope, &r.key, blob, r.updated_at, &r.device, seq),
                )?;
                last = Some(seq);
            }
            tx.commit()?;
            Ok(last)
        })
        .await?;
    if let Some(seq) = seq {
        let _ = st.events.send(Event::RecordsChanged {
            user_id: user_id.into(),
            seq,
            device_id: SERVER_DEVICE.into(),
        });
    }
    Ok(seq)
}

/// Токен для опроса: личный `site_token` первого подписчика, у кого он есть.
/// Мастер-токен (D32) встанет первым, когда S1 добавит `tokens::master_token`
/// (задача 8). Без токена — анонимно.
pub fn token_for(
    conn: &Connection,
    cipher: &crate::crypto::TokenCipher,
    source_id: &str,
    subs: &[Sub],
) -> Option<String> {
    subs.iter().find_map(|s| {
        let blob: Vec<u8> = conn
            .query_row(
                "SELECT value FROM records WHERE user_id=?1 AND kind='site_token' AND scope='' AND key=?2
                   AND value IS NOT NULL",
                (&s.user_id, source_id),
                |r| r.get(0),
            )
            .ok()?;
        let plain = cipher.decrypt(&blob).ok()?;
        let v: Value = serde_json::from_slice(&plain).ok()?;
        v.get("token").and_then(Value::as_str).filter(|t| !t.is_empty()).map(String::from)
    })
}
