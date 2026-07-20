//! IPC-контракт тесты (TESTING §6): форма JSON между фронтом и ядром.
//! Ломающееся переименование поля здесь краснеет раньше, чем разъедутся
//! Svelte-панель и Rust-команды.

use mangadl_core::devtools::{DoctorRow, SiteTestReport, StepResult, StopAfter, TestOpts};
use mangadl_core::SourceStatus;

fn keys(v: &serde_json::Value) -> Vec<String> {
    v.as_object()
        .expect("объект")
        .keys()
        .cloned()
        .collect::<Vec<_>>()
}

#[test]
fn site_test_report_shape_matches_panel() {
    let report = SiteTestReport {
        source_id: "senkuro".into(),
        steps: vec![StepResult {
            name: "search",
            ms: 42,
            ok: true,
            detail: "5 тайтлов".into(),
        }],
        titles_found: 5,
        chapters_found: 0,
        pages_found: 0,
        sample_page_urls: vec!["https://x/1.jpg".into()],
        first_page_preview_b64: Some("AAAA".into()),
        detected_format: Some("jpg".into()),
        branches: vec!["ru".into()],
        error: None,
    };
    let v = serde_json::to_value(&report).expect("сериализуется");
    // Панель читает ровно эти поля (QaPanel.svelte).
    for k in [
        "source_id",
        "steps",
        "titles_found",
        "chapters_found",
        "pages_found",
        "sample_page_urls",
        "first_page_preview_b64",
        "detected_format",
        "branches",
        "error",
    ] {
        assert!(keys(&v).iter().any(|x| x == k), "нет поля {k}");
    }
    assert_eq!(v["steps"][0]["name"], "search");
    assert_eq!(v["steps"][0]["ok"], true);
}

#[test]
fn test_opts_accept_panel_payload() {
    // Панель шлёт {"stop_after":"search","preview":true} и т.п.
    for (raw, expected) in [
        (
            r#"{"stop_after":"search","preview":false}"#,
            StopAfter::Search,
        ),
        (
            r#"{"stop_after":"chapters","preview":false}"#,
            StopAfter::Chapters,
        ),
        (
            r#"{"stop_after":"pages","preview":false}"#,
            StopAfter::Pages,
        ),
        (
            r#"{"stop_after":"download","preview":true}"#,
            StopAfter::Download,
        ),
    ] {
        let opts: TestOpts = serde_json::from_str(raw).expect("разбор опций");
        assert_eq!(opts.stop_after, expected);
    }
}

#[test]
fn doctor_row_shape_matches_panel() {
    let row = DoctorRow {
        id: "mangalib".into(),
        status: SourceStatus::Verified,
        ms: 100,
        skipped: false,
        ok: true,
        message: "ok (1 тайтл)".into(),
        verified_failure: false,
    };
    let v = serde_json::to_value(&row).expect("сериализуется");
    for k in [
        "id",
        "status",
        "ms",
        "skipped",
        "ok",
        "message",
        "verified_failure",
    ] {
        assert!(keys(&v).iter().any(|x| x == k), "нет поля {k}");
    }
    // Статус — lowercase-строка, как в реестре ("verified" и т.д.).
    assert_eq!(v["status"], "verified");
}

#[test]
fn bootstrap_shape_matches_frontend() {
    let v = serde_json::to_value(mangadl_tauri::bootstrap_data()).expect("сериализуется");
    for k in ["mode", "devtools", "sources"] {
        assert!(keys(&v).iter().any(|x| x == k), "нет поля {k}");
    }
    // App.svelte: b.devtools && b.mode; QaPanel: s.id/s.status/s.can_download/s.notes.
    assert_eq!(v["devtools"], cfg!(feature = "devtools"));
    let first = &v["sources"][0];
    for k in [
        "id",
        "name",
        "base_url",
        "lang",
        "can_download",
        "status",
        "notes",
    ] {
        assert!(keys(first).iter().any(|x| x == k), "нет поля {k}");
    }
}

#[cfg(feature = "devtools")]
#[test]
fn record_response_shape_matches_panel() {
    let resp = mangadl_tauri::RecordResponse {
        report: SiteTestReport {
            source_id: "senkuro".into(),
            steps: vec![],
            titles_found: 0,
            chapters_found: 0,
            pages_found: 0,
            sample_page_urls: vec![],
            first_page_preview_b64: None,
            detected_format: None,
            branches: vec![],
            error: None,
        },
        saved: vec!["fixtures/senkuro/recorded/01-x.json".into()],
        error: None,
    };
    let v = serde_json::to_value(&resp).expect("сериализуется");
    for k in ["report", "saved", "error"] {
        assert!(keys(&v).iter().any(|x| x == k), "нет поля {k}");
    }
}
