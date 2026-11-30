//! Хвост D33 по живой цепочке: тик серверного трекера → здоровье сайта →
//! `/v1/tracker/status` → клиентский `covered()`. Сайт, который режет сервер
//! (429), из covered выпадает — его снова проверяют клиенты; ожил — вернулся.
use std::sync::{Arc, Mutex};
use std::time::Duration;

use async_trait::async_trait;
use mangadl_account::client::SyncClient;
use mangadl_account::tracker_hints::fetch_status;
use mangadl_core::error::SourceError;
use mangadl_core::source::{ChapterInfo, MangaSource, PageInfo, SearchResult};
use mangadl_server::testkit::TestServer;
use mangadl_server::tracker::{tick, TrackerCfg};

const H: i64 = 3600 * 1000;

/// Сайт «s1»: отвечает 429, пока `blocked`.
struct Site {
    blocked: Arc<Mutex<bool>>,
}

#[async_trait]
impl MangaSource for Site {
    fn id(&self) -> &'static str {
        "s1"
    }
    fn name(&self) -> &'static str {
        "S1"
    }
    fn base_url(&self) -> &'static str {
        "https://s1.test"
    }
    async fn search(&self, _q: &str, _l: usize) -> Result<Vec<SearchResult>, SourceError> {
        unreachable!()
    }
    async fn get_chapters(&self, _m: &str) -> Result<Vec<ChapterInfo>, SourceError> {
        if *self.blocked.lock().unwrap() {
            return Err(SourceError::Http("s1".into(), "HTTP 429".into()));
        }
        Ok(vec![ChapterInfo {
            chapter_id: "1".into(),
            volume: "1".into(),
            number: "1".into(),
            ..Default::default()
        }])
    }
    async fn get_pages(&self, _m: &str, _c: &ChapterInfo) -> Result<Vec<PageInfo>, SourceError> {
        unreachable!()
    }
}

fn put(srv: &TestServer, user: &str, kind: &str, scope: &str, value: &str) {
    let c = srv.state.db.lock();
    let seq: i64 = c
        .query_row(
            "UPDATE users SET seq=seq+1 WHERE id=?1 RETURNING seq",
            [user],
            |r| r.get(0),
        )
        .unwrap();
    c.execute(
        "INSERT OR REPLACE INTO records(user_id, kind, scope, key, value, updated_at, device, seq)
         VALUES (?1,?2,?3,'',?4,1,'dev',?5)",
        (user, kind, scope, value.as_bytes(), seq),
    )
    .unwrap();
}

#[tokio::test]
async fn blocked_site_leaves_covered_and_returns_after_recovery() {
    let srv = TestServer::start().await;
    srv.set_now(100 * H);
    let s = srv.session("a@x.io", "pc");
    for m in ["m1", "m2", "m3"] {
        put(
            &srv,
            &s.user_id,
            "title",
            m,
            &format!(r#"{{"title":"{m}","sources":{{"s1":"{m}"}}}}"#),
        );
        put(&srv, &s.user_id, "tracked", m, "true");
    }
    let blocked = Arc::new(Mutex::new(false));
    let b2 = blocked.clone();
    let make = move |_: &str, _t: Option<String>| -> Option<Box<dyn MangaSource>> {
        Some(Box::new(Site {
            blocked: b2.clone(),
        }))
    };
    let cfg = TrackerCfg {
        interval_ms: 2 * H,
        gap: Duration::from_millis(1),
        batch: 30,
    };
    let client = SyncClient::new(&srv.base, &s.token, "99.0.0");
    let due = || {
        srv.state
            .db
            .lock()
            .execute("UPDATE tracker_targets SET next_at=0", [])
            .unwrap();
    };

    tick(&srv.state, &make, &cfg).await;
    assert!(
        fetch_status(&client).await.unwrap().covered().is_empty(),
        "ещё не опрошен — клиент проверяет сам"
    );

    due();
    tick(&srv.state, &make, &cfg).await;
    assert!(
        fetch_status(&client)
            .await
            .unwrap()
            .covered()
            .contains("s1"),
        "сервер опросил — covered"
    );

    *blocked.lock().unwrap() = true;
    srv.set_now(101 * H);
    due();
    tick(&srv.state, &make, &cfg).await; // 3 цели → 3 × 429 → down
    let st = fetch_status(&client).await.unwrap();
    assert_eq!(st.sites["s1"].state, "down");
    assert!(
        !st.covered().contains("s1"),
        "серверу недоступен — снова клиенты (D15/D33)"
    );

    *blocked.lock().unwrap() = false;
    srv.set_now(108 * H);
    due();
    tick(&srv.state, &make, &cfg).await; // проба после простоя удалась
    assert!(
        fetch_status(&client)
            .await
            .unwrap()
            .covered()
            .contains("s1"),
        "ожил — снова сервер"
    );
}
