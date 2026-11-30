//! Сходимость (спека §13): два клиента + сервер, случайные правки с офлайном.
use mangadl_account::{client::SyncClient, sim, Account};
use mangadl_server::testkit::TestServer;
use mangadl_sync::Kind;
use serde_json::json;

struct Pair {
    _ta: tempfile::TempDir,
    _tb: tempfile::TempDir,
    a: Account,
    b: Account,
    ca: SyncClient,
    cb: SyncClient,
}

fn pair(srv: &TestServer) -> Pair {
    let (sa, sb) = (srv.session("a@x.io", "A"), srv.session("a@x.io", "B"));
    let (ta, tb) = (tempfile::tempdir().unwrap(), tempfile::tempdir().unwrap());
    Pair {
        a: Account::open(ta.path(), &sa.device_id).unwrap(),
        b: Account::open(tb.path(), &sb.device_id).unwrap(),
        ca: SyncClient::new(&srv.base, &sa.token, "99.0.0"),
        cb: SyncClient::new(&srv.base, &sb.token, "99.0.0"),
        _ta: ta,
        _tb: tb,
    }
}

#[tokio::test]
async fn random_edits_converge_for_many_seeds() {
    for seed in 1..=20 {
        // Поток синков симулятора упирается в лимит 60/мин — снимаем его.
        let srv = TestServer::start_with(|c| c.rate_per_min = 1_000_000).await;
        let p = pair(&srv);
        let cfg = sim::SimConfig {
            seed,
            steps: 200,
            titles: 4,
        };
        let rep = sim::run(&p.a, &p.ca, &p.b, &p.cb, &cfg)
            .await
            .unwrap_or_else(|e| panic!("seed {seed}: {e}"));
        assert!(rep.records > 0 && rep.syncs > 3);
    }
}

#[tokio::test]
async fn deleted_bookmark_does_not_come_back() {
    let srv = TestServer::start().await;
    let p = pair(&srv);
    let bm = json!({"chapter": "1-1", "page": 3, "note": ""});
    p.a.put_local(Kind::Bookmark, "u1", "1-1:3", Some(bm))
        .unwrap();
    p.ca.sync(&p.a).await.unwrap();
    p.cb.sync(&p.b).await.unwrap();
    p.b.remove_bookmark("u1", "1-1:3").unwrap();
    p.cb.sync(&p.b).await.unwrap();
    p.ca.sync(&p.a).await.unwrap();
    p.ca.sync(&p.a).await.unwrap();
    p.cb.sync(&p.b).await.unwrap();
    assert!(p.a.title_state("u1").unwrap().bookmarks.is_empty());
    assert!(p.b.title_state("u1").unwrap().bookmarks.is_empty());
}

#[tokio::test]
async fn title_downloaded_on_two_devices_from_different_sites_becomes_one_uid() {
    let srv = TestServer::start().await;
    let p = pair(&srv);
    let mut ma = mangadl_core::MangaMeta::new("Берсерк");
    ma.sources.insert("mangalib".into(), "1".into());
    let mut mb = mangadl_core::MangaMeta::new("Берсерк");
    mb.sources.insert("remanga".into(), "7".into());
    assert_ne!(ma.uid, mb.uid);
    p.a.put_title(&ma).unwrap();
    p.a.put_local(Kind::Read, &ma.uid, "1-1", Some(json!({})))
        .unwrap();
    p.b.put_title(&mb).unwrap();
    p.b.put_local(Kind::Read, &mb.uid, "1-2", Some(json!({})))
        .unwrap();
    p.ca.sync(&p.a).await.unwrap();
    let out = p.cb.sync(&p.b).await.unwrap();
    assert_eq!(out.aliases.len(), 1, "сервер склеил тайтлы");
    assert_eq!(
        p.b.pending().unwrap(),
        0,
        "перенесённое по алиасу отправлено тем же синком"
    );
    p.ca.sync(&p.a).await.unwrap();
    p.cb.sync(&p.b).await.unwrap();
    assert_eq!(p.a.all_records().unwrap(), p.b.all_records().unwrap());
    let st = p.b.title_state(&mb.uid).unwrap();
    assert_eq!(st.read.len(), 2, "старый uid ведёт к склеенному тайтлу");
}

/// «Убрать из Моё»: tombstones тайтла и его состояния уходят через outbox,
/// другое устройство их принимает (LWW), тайтл не возвращается в «без папки».
/// Инвентарь чужого устройства не трогаем — его пишет только владелец.
#[tokio::test]
async fn forgotten_title_is_gone_everywhere_and_stays_gone() {
    use std::collections::HashSet;
    let srv = TestServer::start().await;
    let p = pair(&srv);
    let mut m = mangadl_core::MangaMeta::new("Берсерк");
    m.sources.insert("mangalib".into(), "1".into());
    let uid = m.uid.clone();
    p.a.put_title(&m).unwrap();
    p.a.put_local(Kind::Tracked, &uid, "", Some(json!(true)))
        .unwrap();
    p.a.put_local(
        Kind::Progress,
        &uid,
        "",
        Some(json!({"chapter": "1-114", "page": 24})),
    )
    .unwrap();
    let bm = json!({"chapter": "1-3", "page": 2, "note": ""});
    p.a.put_local(Kind::Bookmark, &uid, "1-3:2", Some(bm))
        .unwrap();
    p.a.put_local(Kind::Read, &uid, "1-1", Some(json!({})))
        .unwrap();
    let inv = json!({"count": 1});
    let dev_a = p.a.device_id().to_string();
    p.a.put_local(Kind::Inventory, &uid, &dev_a, Some(inv))
        .unwrap();
    let recent = json!({"title": "Берсерк", "source_id": "mangalib", "manga_id": "1"});
    let other = json!({"title": "Фрирен", "source_id": "mangalib", "manga_id": "2"});
    p.a.put_local(Kind::Recent, "", "mangalib:1", Some(recent))
        .unwrap();
    p.a.put_local(Kind::Recent, "", "mangalib:2", Some(other))
        .unwrap();
    p.ca.sync(&p.a).await.unwrap();
    p.cb.sync(&p.b).await.unwrap();
    let none = HashSet::new();
    assert_eq!(p.b.titles_without(&none).unwrap().len(), 1);

    // B: «Убрать из Моё» — 5 полей тайтла + «Недавно смотрел» по источнику.
    assert_eq!(p.b.forget_title(&uid).unwrap(), 6);
    assert_eq!(p.b.pending().unwrap(), 6, "tombstones легли в outbox");
    assert!(p.b.titles_without(&none).unwrap().is_empty());
    assert_eq!(p.b.forget_title(&uid).unwrap(), 0, "повтор — no-op");
    p.cb.sync(&p.b).await.unwrap();
    p.ca.sync(&p.a).await.unwrap();
    p.cb.sync(&p.b).await.unwrap();

    for acc in [&p.a, &p.b] {
        assert!(acc.titles_without(&none).unwrap().is_empty());
        assert_eq!(acc.title_state(&uid).unwrap(), Default::default());
        assert_eq!(acc.title_meta(&uid).unwrap(), None);
        let rec = acc.get(Kind::Title, &uid, "").unwrap().unwrap();
        assert!(rec.value.is_none(), "tombstone записи title");
        let keys: Vec<String> = acc
            .history_list(mangadl_sync::ipc::HistoryKind::Recent)
            .unwrap()
            .into_iter()
            .map(|h| h.key)
            .collect();
        assert_eq!(keys, ["mangalib:2"], "чужой тайтл в истории остался");
        let inv = acc.get(Kind::Inventory, &uid, &dev_a).unwrap().unwrap();
        assert!(inv.value.is_some(), "инвентарь A пишет только A");
    }
    assert_eq!(p.a.all_records().unwrap(), p.b.all_records().unwrap());
}
