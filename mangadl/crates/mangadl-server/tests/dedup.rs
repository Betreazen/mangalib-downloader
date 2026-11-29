//! Склейка дублей тайтлов и алиасы uid (спека §4).
use mangadl_server::testkit::TestServer;
use mangadl_sync::{Alias, Kind, Record, SyncResponse};
use serde_json::json;

fn title(uid: &str, name: &str, sources: serde_json::Value, t: i64) -> Record {
    Record {
        kind: Kind::Title,
        scope: uid.into(),
        key: "".into(),
        value: Some(json!({"title": name, "norm_title": name.to_lowercase(),
                           "sources": sources, "cover_url": "", "adult": false})),
        updated_at: t,
        device: "D".into(),
    }
}

fn read(uid: &str, ch: &str) -> Record {
    Record {
        kind: Kind::Read,
        scope: uid.into(),
        key: ch.into(),
        value: Some(json!({})),
        updated_at: 5,
        device: "D".into(),
    }
}

async fn push(srv: &TestServer, token: &str, recs: Vec<Record>) -> SyncResponse {
    srv.client(token)
        .post("/v1/sync", &json!({"cursor": 0, "push": recs}))
        .await
        .json()
        .await
        .unwrap()
}

async fn everything(srv: &TestServer) -> SyncResponse {
    let s = srv.session("a@x.io", "observer");
    push(srv, &s.token, vec![]).await
}

#[tokio::test]
async fn shared_source_pair_glues_and_moves_records() {
    let srv = TestServer::start().await;
    let a = srv.session("a@x.io", "pc");
    let b = srv.session("a@x.io", "laptop");
    push(
        &srv,
        &a.token,
        vec![
            title("old", "Берсерк", json!({"mangalib": "1", "desu": "5"}), 1),
            read("old", "1-1"),
        ],
    )
    .await;
    let resp = push(
        &srv,
        &b.token,
        vec![
            title(
                "new",
                "Berserk",
                json!({"mangalib": "1", "remanga": "7"}),
                2,
            ),
            read("new", "1-2"),
        ],
    )
    .await;
    assert_eq!(
        resp.aliases,
        vec![Alias {
            from: "new".into(),
            to: "old".into()
        }]
    );
    let all = everything(&srv).await;
    assert!(
        all.pull.iter().all(|r| r.scope == "old"),
        "под новым uid ничего не осталось"
    );
    let t = all.pull.iter().find(|r| r.kind == Kind::Title).unwrap();
    assert_eq!(
        t.value.as_ref().unwrap()["sources"],
        json!({"mangalib": "1", "remanga": "7", "desu": "5"})
    );
    assert_eq!(all.pull.iter().filter(|r| r.kind == Kind::Read).count(), 2);
    // Склеенный title (с desu от A) не равен присланному — он возвращается B.
    assert!(resp
        .pull
        .iter()
        .any(|r| r.kind == Kind::Title && r.scope == "old"));
}

#[tokio::test]
async fn equal_norm_title_glues_only_without_site_conflict() {
    let srv = TestServer::start().await;
    let a = srv.session("a@x.io", "pc");
    push(
        &srv,
        &a.token,
        vec![title("t1", "Берсерк", json!({"mangalib": "1"}), 1)],
    )
    .await;
    let ok = push(
        &srv,
        &a.token,
        vec![title("t2", "Берсерк", json!({"remanga": "7"}), 2)],
    )
    .await;
    assert_eq!(ok.aliases.len(), 1);
    let conflict = push(
        &srv,
        &a.token,
        vec![title("t3", "Берсерк", json!({"mangalib": "999"}), 3)],
    )
    .await;
    assert!(
        conflict.aliases.iter().all(|al| al.from != "t3"),
        "разные manga_id одного сайта — разные тайтлы"
    );
}

#[tokio::test]
async fn late_records_with_old_uid_follow_alias() {
    let srv = TestServer::start().await;
    let a = srv.session("a@x.io", "pc");
    push(
        &srv,
        &a.token,
        vec![title("old", "X", json!({"mangalib": "1"}), 1)],
    )
    .await;
    push(
        &srv,
        &a.token,
        vec![title("new", "Y", json!({"mangalib": "1"}), 2)],
    )
    .await;
    push(&srv, &a.token, vec![read("new", "9-9")]).await;
    let all = everything(&srv).await;
    assert!(all
        .pull
        .iter()
        .any(|r| r.kind == Kind::Read && r.scope == "old" && r.key == "9-9"));
}
