//! Один тик трекера (спека S3 §4.2–4.4): пересобрать цели, выбрать созревшие,
//! опросить — каждый сайт своей последовательной очередью с паузой, сайты
//! параллельно, — записать результат в синк подписчикам.
use std::collections::{BTreeMap, HashMap};

use mangadl_core::error::SourceError;
use mangadl_core::source::ChapterInfo;
use mangadl_sync::Record;

use super::schedule::{self, Outcome, SiteHealth, SiteState};
use super::targets::{self, Sub, TargetKey};
use super::{MakeSource, TrackerCfg};
use crate::error::ApiError;
use crate::state::AppState;

/// Цель, созревшая к опросу.
struct Due {
    manga_id: String,
    keys: Option<Vec<String>>,
}

/// Что собрал подготовительный шаг тика.
struct Plan {
    subs: BTreeMap<TargetKey, Vec<Sub>>,
    writes: BTreeMap<String, Vec<Record>>,
    queues: BTreeMap<String, (SiteHealth, Vec<Due>)>,
}

pub fn load_health(conn: &rusqlite::Connection) -> rusqlite::Result<HashMap<String, SiteHealth>> {
    let mut stmt =
        conn.prepare("SELECT source_id, state, strikes, until, down_ms FROM tracker_sites")?;
    let rows = stmt.query_map([], |r| {
        Ok((
            r.get::<_, String>(0)?,
            SiteHealth {
                state: SiteState::parse(&r.get::<_, String>(1)?),
                strikes: r.get(2)?,
                until: r.get::<_, Option<i64>>(3)?.unwrap_or(0),
                down_ms: r.get(4)?,
            },
        ))
    })?;
    rows.collect()
}

fn prepare(conn: &mut rusqlite::Connection, now: i64, cfg: &TrackerCfg) -> Result<Plan, ApiError> {
    let tx = conn.transaction()?;
    let subs = targets::subscriptions(&tx)?;
    let keys = targets::sync_targets(&tx, &subs, now, cfg.interval_ms)?;
    let live = targets::tracker_records(&tx)?;
    let writes = targets::reconcile(&subs, &keys, &live, now);
    let health = load_health(&tx)?;
    let mut queues: BTreeMap<String, (SiteHealth, Vec<Due>)> = BTreeMap::new();
    {
        let mut stmt = tx.prepare(
            "SELECT source_id, manga_id, keys FROM tracker_targets WHERE next_at<=?1 ORDER BY next_at",
        )?;
        let rows = stmt.query_map([now], |r| {
            Ok((
                r.get::<_, String>(0)?,
                r.get::<_, String>(1)?,
                r.get::<_, Option<String>>(2)?,
            ))
        })?;
        for row in rows {
            let (sid, manga_id, k) = row?;
            let h = health.get(&sid).copied().unwrap_or_default();
            if !schedule::site_ready(&h, now) {
                continue;
            }
            // Сайт после простоя — один пробный опрос, а не вся пачка.
            let cap = if h.state == SiteState::Down {
                1
            } else {
                cfg.batch
            };
            let (_, q) = queues.entry(sid).or_insert((h, Vec::new()));
            if q.len() < cap {
                q.push(Due {
                    manga_id,
                    keys: k.and_then(|s| serde_json::from_str(&s).ok()),
                });
            }
        }
    }
    tx.commit()?;
    Ok(Plan {
        subs,
        writes,
        queues,
    })
}

/// Ключи глав сайта: уникальные по (том, номер), в порядке сайта.
fn chapter_keys(chapters: &[ChapterInfo]) -> Vec<String> {
    mangadl_core::service::unique_chapters(chapters)
        .iter()
        .map(ChapterInfo::key)
        .collect()
}

/// Итог опроса одной цели для записи в БД.
struct Polled {
    sid: String,
    manga_id: String,
    res: Result<Vec<String>, String>,
    health: SiteHealth,
    now: i64,
    next: i64,
}

/// Сохранить итог опроса: ключи и срок цели, здоровье сайта.
fn save_poll(conn: &mut rusqlite::Connection, p: &Polled) -> Result<(), ApiError> {
    let tx = conn.transaction()?;
    let (sid, manga_id, res, health, now, next) =
        (&p.sid, &p.manga_id, &p.res, p.health, p.now, p.next);
    match res {
        Ok(keys) => {
            let json = serde_json::to_string(keys).map_err(ApiError::internal)?;
            tx.execute(
                "UPDATE tracker_targets SET keys=?3, next_at=?4, last_ok_at=?5, fails=0, last_error=NULL
                 WHERE source_id=?1 AND manga_id=?2",
                (sid, manga_id, json, next, now),
            )?;
        }
        Err(e) if health.state == SiteState::Ok => {
            tx.execute(
                "UPDATE tracker_targets SET next_at=?3, fails=fails+1, last_error=?4
                 WHERE source_id=?1 AND manga_id=?2",
                (sid, manga_id, next, e),
            )?;
        }
        // Сайт ушёл в down/client: цель не сдвигаем — опросим, когда сайт оживёт.
        Err(e) => {
            tx.execute(
                "UPDATE tracker_targets SET fails=fails+1, last_error=?3 WHERE source_id=?1 AND manga_id=?2",
                (sid, manga_id, e),
            )?;
        }
    }
    tx.execute(
        "INSERT INTO tracker_sites(source_id, state, strikes, until, down_ms, last_ok_at, last_error)
         VALUES (?1, ?2, ?3, ?4, ?5, CASE WHEN ?6 THEN ?7 END, ?8)
         ON CONFLICT(source_id) DO UPDATE SET state=?2, strikes=?3, until=?4, down_ms=?5,
           last_ok_at=CASE WHEN ?6 THEN ?7 ELSE last_ok_at END,
           last_error=CASE WHEN ?6 THEN last_error ELSE ?8 END",
        (
            sid,
            health.state.as_str(),
            health.strikes,
            health.until,
            health.down_ms,
            res.is_ok(),
            now,
            res.as_ref().err(),
        ),
    )?;
    tx.commit()?;
    Ok(())
}

/// Очередь одного сайта: опросы по одному, пауза `gap` между ними.
async fn poll_site(
    st: &AppState,
    make: &MakeSource,
    cfg: &TrackerCfg,
    sid: String,
    mut health: SiteHealth,
    queue: Vec<Due>,
    subs: &BTreeMap<TargetKey, Vec<Sub>>,
) -> usize {
    let mut polled = 0;
    for due in queue {
        if polled > 0 {
            tokio::time::sleep(cfg.gap).await;
        }
        if !schedule::site_ready(&health, st.now_ms()) {
            break; // сайт ушёл в down посреди пачки
        }
        let key = (sid.clone(), due.manga_id.clone());
        let list = subs.get(&key).cloned().unwrap_or_default();
        let token = {
            let (st2, sid2, list2) = (st.clone(), sid.clone(), list.clone());
            st.db
                .call(move |c| targets::token_for(c, &st2.cipher, &sid2, &list2))
                .await
                .unwrap_or(None)
        };
        let res: Result<Vec<String>, SourceError> = match make(&sid, token) {
            Some(src) => src
                .get_chapters(&due.manga_id)
                .await
                .map(|c| chapter_keys(&c)),
            None => Err(SourceError::NotImplemented(
                sid.clone(),
                "неизвестный источник".into(),
            )),
        };
        polled += 1;
        let now = st.now_ms();
        let outcome = match &res {
            Ok(_) => Outcome::Ok,
            Err(e) => schedule::classify(e),
        };
        health = schedule::next_health(health, outcome, now);
        let res = res.map_err(|e| e.to_string());
        if let Err(e) = &res {
            tracing::warn!(source = %sid, manga = %due.manga_id, error = %e, "трекер: опрос не удался");
        }
        let p = Polled {
            sid: sid.clone(),
            manga_id: due.manga_id.clone(),
            res: res.clone(),
            health,
            now,
            next: schedule::next_poll_at(now, cfg.interval_ms, rand::random()),
        };
        if let Err(e) = st.db.call(move |c| save_poll(c, &p)).await {
            tracing::warn!(source = %sid, error = e.message, "трекер: итог опроса не сохранён");
            continue;
        }
        if let Ok(keys) = res {
            let fresh = schedule::new_keys(due.keys.as_deref(), &keys);
            // Первый опрос — базовая запись всем; дальше — только при новых главах.
            if due.keys.is_none() || !fresh.is_empty() {
                let v = targets::tracker_value(&due.manga_id, &keys, &fresh, now);
                let mut by_user: BTreeMap<String, Vec<Record>> = BTreeMap::new();
                for s in &list {
                    by_user
                        .entry(s.user_id.clone())
                        .or_default()
                        .push(targets::tracker_record(&s.uid, &sid, Some(v.clone()), now));
                }
                write_all(st, by_user).await;
            }
        }
    }
    polled
}

async fn write_all(st: &AppState, writes: BTreeMap<String, Vec<Record>>) {
    for (user, recs) in writes {
        if let Err(e) = crate::sync::store::write_as_server(st, &user, recs).await {
            tracing::warn!(user = %user, error = e.message, "трекер: запись в синк не удалась");
        }
    }
}

/// Один тик. Возвращает число опросов сайтов (для тестов и симулятора).
pub async fn tick(st: &AppState, make: &MakeSource, cfg: &TrackerCfg) -> usize {
    let now = st.now_ms();
    let cfg2 = *cfg;
    let plan = match st.db.call(move |c| prepare(c, now, &cfg2)).await {
        Ok(p) => p,
        Err(e) => {
            tracing::warn!(error = e.message, "трекер: подготовка тика не удалась");
            return 0;
        }
    };
    write_all(st, plan.writes).await;
    let subs = &plan.subs;
    let runs = plan
        .queues
        .into_iter()
        .map(|(sid, (h, q))| poll_site(st, make, cfg, sid, h, q, subs));
    futures_util::future::join_all(runs).await.into_iter().sum()
}
