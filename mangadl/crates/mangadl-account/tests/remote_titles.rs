//! D60: тайтл, скачанный только на B, на A (без папки) виден и правится по uid.
use std::collections::BTreeMap;

use mangadl_account::{client::SyncClient, remote::local_uids, Account};
use mangadl_server::testkit::TestServer;
use mangadl_sync::Kind;
use serde_json::json;

#[tokio::test]
async fn title_without_dir_is_visible_and_editable_by_uid() {
    let srv = TestServer::start().await;
    let (sa, sb) = (srv.session("a@x.io", "A"), srv.session("a@x.io", "B"));
    let (ta, tb) = (tempfile::tempdir().unwrap(), tempfile::tempdir().unwrap());
    let a = Account::open(&ta.path().join("acc"), &sa.device_id).unwrap();
    let b = Account::open(&tb.path().join("acc"), &sb.device_id).unwrap();
    let ca = SyncClient::new(&srv.base, &sa.token, "99.0.0");
    let cb = SyncClient::new(&srv.base, &sb.token, "99.0.0");

    // B скачал тайтл: manga.json есть только в его Library.
    let lib_b = mangadl_core::Library::new(tb.path());
    lib_b
        .ensure_title("Берсерк", "mangalib", "1", "https://c/1.jpg", None)
        .unwrap();
    let meta = lib_b.read_meta("Берсерк").unwrap();
    b.put_title(&meta).unwrap();
    b.put_local(Kind::Tracked, &meta.uid, "", Some(json!(true)))
        .unwrap();
    b.put_local(
        Kind::Progress,
        &meta.uid,
        "",
        Some(json!({"chapter": "1-3", "page": 7})),
    )
    .unwrap();
    cb.sync(&b).await.unwrap();
    ca.sync(&a).await.unwrap();

    // На A папки нет — тайтл в списке «без папки» с прогрессом и отметкой.
    let lib_a = mangadl_core::Library::new(ta.path());
    let remote = a.titles_without(&local_uids(&lib_a)).unwrap();
    assert_eq!(remote.len(), 1);
    let r = &remote[0];
    assert_eq!(
        (r.uid.as_str(), r.title.as_str(), r.tracked),
        (meta.uid.as_str(), "Берсерк", true)
    );
    assert_eq!(
        r.progress.as_ref().map(|p| (p.chapter.as_str(), p.page)),
        Some(("1-3", 7))
    );
    // На B он локальный — в списке его нет.
    assert!(b.titles_without(&local_uids(&lib_b)).unwrap().is_empty());

    // state_by_uid: та же проекция TitleState + метаданные из записи title.
    let st = a.state_by_uid(&meta.uid).unwrap();
    assert_eq!(st.state.progress.as_ref().unwrap().page, 7);
    let m = st.meta.unwrap();
    assert_eq!(
        (m.cover_url.as_str(), m.sources["mangalib"].as_str()),
        ("https://c/1.jpg", "1")
    );

    // Правка на A по uid (закладка, снять отслеживание) доходит до B.
    let patch: mangadl_core::TitleState = serde_json::from_value(json!({
        "bookmarks": {"1-3:2": {"chapter": "1-3", "page": 2, "updated_at": 1}},
        "tracked": {"value": false, "updated_at": 1}
    }))
    .unwrap();
    a.patch_state(&meta.uid, &patch).unwrap();
    ca.sync(&a).await.unwrap();
    cb.sync(&b).await.unwrap();
    let on_b = b.title_state(&meta.uid).unwrap();
    assert_eq!(on_b.bookmarks.len(), 1);
    assert!(!on_b.tracked.unwrap().value);

    // Скачали тот же тайтл на A → uid берётся из аккаунта, а не новый.
    let src = BTreeMap::from([("mangalib".to_string(), "1".to_string())]);
    assert_eq!(
        a.uid_for_sources(&src).unwrap().as_deref(),
        Some(meta.uid.as_str())
    );
    let other = BTreeMap::from([("remanga".to_string(), "9".to_string())]);
    assert_eq!(a.uid_for_sources(&other).unwrap(), None);
}
