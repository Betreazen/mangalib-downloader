//! Импорт v2 на фикстурной библиотеке (спека §9, §13).
use mangadl_account::{import_v2, Account};
use mangadl_core::Library;
use mangadl_sync::Kind;

fn fixture(root: &std::path::Path) -> (Library, std::path::PathBuf) {
    let lib = Library::new(root);
    lib.ensure_title("Берсерк", "mangalib", "1", "", None)
        .unwrap();
    let st: mangadl_core::TitleState = serde_json::from_str(
        r#"{"tracked":{"value":true,"updated_at":100},
            "read":{"1-1":{"updated_at":101},"1-2":{"updated_at":102}},
            "bookmarks":{"1-1:3":{"chapter":"1-1","page":3,"note":"","updated_at":103}}}"#,
    )
    .unwrap();
    lib.write_state("Берсерк", &st).unwrap();
    let tokens = root.join("tokens.json");
    std::fs::write(&tokens, r#"{"mangalib":"JWT","remanga":""}"#).unwrap();
    (lib, tokens)
}

#[test]
fn scan_counts_and_apply_is_idempotent() {
    let tmp = tempfile::tempdir().unwrap();
    let (lib, tokens) = fixture(tmp.path());
    let settings = serde_json::json!({"theme": "dark", "outputRoot": "C:/x"});
    let s = import_v2::scan(&lib, &tokens, Some(&settings));
    assert_eq!(
        (s.titles, s.read, s.bookmarks, s.logins, s.settings),
        (1, 2, 1, 1, 1)
    );
    assert_eq!(
        (s.tracked, s.sites.clone()),
        (1, vec!["mangalib".to_string()])
    );
    assert!(s.path.ends_with("Library"), "путь библиотеки: {}", s.path);
    assert!(s.last_used_ms.is_some_and(|t| t > 0), "последний запуск v2");
    let acc = Account::open(&tmp.path().join("acc"), "dev").unwrap();
    import_v2::apply(&acc, &lib, &tokens, Some(&settings)).unwrap();
    let before = acc.all_records().unwrap();
    let uid = lib.read_meta("Берсерк").unwrap().uid;
    assert_eq!(acc.title_state(&uid).unwrap().read.len(), 2);
    let tracked = acc.get(Kind::Tracked, &uid, "").unwrap().unwrap();
    assert_eq!(tracked.updated_at, 100_000, "секунды → мс");
    assert_eq!(acc.effective_tokens().unwrap()["mangalib"], "JWT");
    assert_eq!(acc.settings_get().unwrap()["theme"], "dark");
    import_v2::apply(&acc, &lib, &tokens, Some(&settings)).unwrap();
    assert_eq!(
        acc.all_records().unwrap(),
        before,
        "повторный импорт ничего не меняет"
    );
    let state_json = lib.title_dir("Берсерк").join("state.json");
    assert!(state_json.exists(), "state.json остаётся на диске");
}

#[test]
fn old_export_file_is_accepted() {
    let src = tempfile::tempdir().unwrap();
    let (lib_src, _) = fixture(src.path());
    let file = lib_src.export();
    let dst = tempfile::tempdir().unwrap();
    let lib = Library::new(dst.path());
    let acc = Account::open(&dst.path().join("acc"), "dev").unwrap();
    let s = import_v2::apply_export_file(&acc, &lib, &file).unwrap();
    assert_eq!(s.titles, 1);
    let uid = lib.read_meta("Берсерк").unwrap().uid;
    assert_eq!(acc.title_state(&uid).unwrap().bookmarks.len(), 1);
}
