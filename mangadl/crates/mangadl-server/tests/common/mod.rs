//! Общее для тестов трекера: фейковые сайты с журналом вызовов, записи синка
//! напрямую в БД, сервер с модулем трекера.
#![allow(dead_code)]

use std::collections::HashMap;
use std::sync::{Arc, Mutex};

use async_trait::async_trait;
use mangadl_core::error::SourceError;
use mangadl_core::source::{ChapterInfo, MangaSource, PageInfo, SearchResult};
use mangadl_server::db::Migration;
use mangadl_server::modules::Module;
use mangadl_server::testkit::TestServer;
use serde_json::{json, Value};

/// ВРЕМЕННО: таблица `records` из плана S1 (задача 6, модуль sync). Когда
/// sync появится в `modules()`, этот модуль убрать — таблица будет его.
const RECORDS: &[Migration] = &[Migration {
    name: "001_records",
    sql: "
CREATE TABLE records(
  user_id TEXT NOT NULL REFERENCES users(id) ON DELETE CASCADE,
  kind TEXT NOT NULL, scope TEXT NOT NULL, key TEXT NOT NULL,
  value BLOB, updated_at INTEGER NOT NULL, device TEXT NOT NULL, seq INTEGER NOT NULL,
  PRIMARY KEY(user_id, kind, scope, key));
CREATE INDEX records_seq ON records(user_id, seq);",
}];

pub async fn server() -> TestServer {
    TestServer::start_with_modules(|m| {
        if !m.iter().any(|x| x.name == "sync") {
            m.push(Module {
                name: "test_records",
                migrations: RECORDS,
                ..Module::EMPTY
            });
        }
        m.push(mangadl_server::tracker::MODULE);
    })
    .await
}

/// Поведение фейкового сайта.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Mode {
    Ok,
    TooMany,
    Bridge,
}

/// Общее состояние фейковых сайтов: главы, режим сайта, журнал вызовов.
#[derive(Default)]
pub struct Sites {
    /// `(сайт, manga_id)` → номера глав тома 1.
    pub chapters: HashMap<(String, String), Vec<u32>>,
    pub mode: HashMap<String, Mode>,
    /// `(сайт, manga_id, tokio-время вызова, токен)`.
    pub calls: Vec<(String, String, tokio::time::Instant, Option<String>)>,
}

pub type Shared = Arc<Mutex<Sites>>;

struct Fake {
    id: String,
    token: Option<String>,
    sites: Shared,
}

#[async_trait]
impl MangaSource for Fake {
    fn id(&self) -> &'static str {
        "fake"
    }
    fn name(&self) -> &'static str {
        "Fake"
    }
    fn base_url(&self) -> &'static str {
        "https://fake.test"
    }
    async fn search(&self, _q: &str, _l: usize) -> Result<Vec<SearchResult>, SourceError> {
        unreachable!("трекер не ищет")
    }
    async fn get_chapters(&self, manga_id: &str) -> Result<Vec<ChapterInfo>, SourceError> {
        let mut s = self.sites.lock().unwrap();
        s.calls.push((
            self.id.clone(),
            manga_id.into(),
            tokio::time::Instant::now(),
            self.token.clone(),
        ));
        match s.mode.get(&self.id).copied().unwrap_or(Mode::Ok) {
            Mode::TooMany => return Err(SourceError::Http(self.id.clone(), "HTTP 429".into())),
            Mode::Bridge => {
                return Err(SourceError::NotImplemented(
                    self.id.clone(),
                    "нужен мост".into(),
                ))
            }
            Mode::Ok => {}
        }
        let nums = s
            .chapters
            .get(&(self.id.clone(), manga_id.to_string()))
            .cloned()
            .unwrap_or_default();
        Ok(nums
            .into_iter()
            .map(|n| ChapterInfo {
                chapter_id: n.to_string(),
                volume: "1".into(),
                number: n.to_string(),
                ..Default::default()
            })
            .collect())
    }
    async fn get_pages(&self, _m: &str, _c: &ChapterInfo) -> Result<Vec<PageInfo>, SourceError> {
        unreachable!("трекер не качает")
    }
}

pub fn maker(
    sites: &Shared,
) -> impl Fn(&str, Option<String>) -> Option<Box<dyn MangaSource>> + Send + Sync {
    let sites = sites.clone();
    move |id: &str, token: Option<String>| -> Option<Box<dyn MangaSource>> {
        Some(Box::new(Fake {
            id: id.into(),
            token,
            sites: sites.clone(),
        }))
    }
}

/// Запись синка прямо в БД (как её положил бы синк S1).
pub fn put(srv: &TestServer, user: &str, kind: &str, scope: &str, key: &str, value: Option<Value>) {
    let c = srv.state.db.lock();
    let seq: i64 = c
        .query_row(
            "UPDATE users SET seq=seq+1 WHERE id=?1 RETURNING seq",
            [user],
            |r| r.get(0),
        )
        .unwrap();
    let blob = value.map(|v| serde_json::to_vec(&v).unwrap());
    c.execute(
        "INSERT OR REPLACE INTO records(user_id, kind, scope, key, value, updated_at, device, seq)
         VALUES (?1,?2,?3,?4,?5,?6,'dev',?7)",
        (user, kind, scope, key, blob, srv.state.now_ms(), seq),
    )
    .unwrap();
}

/// tracked-тайтл пользователя с одним источником.
pub fn track(srv: &TestServer, user: &str, uid: &str, sid: &str, mid: &str) {
    put(
        srv,
        user,
        "title",
        uid,
        "",
        Some(json!({ "title": uid, "sources": { sid: mid } })),
    );
    put(srv, user, "tracked", uid, "", Some(json!(true)));
}

/// Запись `tracker` пользователя: `None` — нет или tombstone.
pub fn tracker_rec(srv: &TestServer, user: &str, uid: &str, sid: &str) -> Option<Value> {
    let c = srv.state.db.lock();
    let v: Option<Option<String>> = c
        .query_row(
            "SELECT CAST(value AS TEXT) FROM records WHERE user_id=?1 AND kind='tracker' AND scope=?2 AND key=?3",
            (user, uid, sid),
            |r| r.get(0),
        )
        .ok();
    v.flatten().map(|s| serde_json::from_str(&s).unwrap())
}

pub fn targets_count(srv: &TestServer) -> i64 {
    srv.state
        .db
        .lock()
        .query_row("SELECT COUNT(*) FROM tracker_targets", [], |r| r.get(0))
        .unwrap()
}

/// Сделать все цели созревшими (вместо ожидания первого размазанного опроса).
pub fn make_all_due(srv: &TestServer) {
    srv.state
        .db
        .lock()
        .execute("UPDATE tracker_targets SET next_at=0", [])
        .unwrap();
}
