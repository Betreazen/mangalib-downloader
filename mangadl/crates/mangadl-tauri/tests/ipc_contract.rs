//! IPC-контракт тесты: форма JSON между фронтом и ядром.
//! Ломающееся переименование поля здесь краснеет раньше, чем разъедутся
//! Svelte-панель и Rust-команды.

use mangadl_core::devtools::{DoctorRow, SiteTestReport, StepResult, StopAfter, TestOpts};
use mangadl_core::{AggregatedTitle, ChapterInfo, SearchResult, SourceMatch, SourceStatus};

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
    let v = serde_json::to_value(mangadl_tauri_lib::bootstrap_data()).expect("сериализуется");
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

// ---------- Контракт основного UI ----------

fn sample_title() -> AggregatedTitle {
    AggregatedTitle {
        key_title: "Берсерк".into(),
        matches: vec![SourceMatch {
            result: SearchResult {
                source_id: "senkuro".into(),
                manga_id: "berserk".into(),
                title: "Берсерк".into(),
                alt_titles: vec!["Berserk".into()],
                url: "https://senkuro.org/manga/berserk".into(),
                ..Default::default()
            },
            chapters_count: Some(50),
        }],
    }
}

#[test]
fn aggregated_title_roundtrips_through_frontend() {
    // Поиск отдаёт тайтл фронту; фронт возвращает его же в enrich_title —
    // сериализация обязана быть обратимой без потерь ключевых полей.
    let v = serde_json::to_value(sample_title()).expect("сериализуется");
    for k in ["key_title", "matches"] {
        assert!(keys(&v).iter().any(|x| x == k), "нет поля {k}");
    }
    let m = &v["matches"][0];
    assert_eq!(m["chapters_count"], 50);
    // Search.svelte читает result.source_id/title/url/chapters_count.
    for k in ["source_id", "manga_id", "title", "url"] {
        assert!(keys(&m["result"]).iter().any(|x| x == k), "нет поля {k}");
    }
    let back: AggregatedTitle = serde_json::from_value(v).expect("разбор обратно");
    assert_eq!(back.key_title, "Берсерк");
    assert_eq!(back.matches[0].chapters_count, Some(50));
    assert_eq!(
        back.best().expect("непустая группа").result.manga_id,
        "berserk"
    );
}

#[test]
fn chapter_info_roundtrips_through_frontend() {
    // get_chapters -> фронт -> download_chapters: те же объекты возвращаются.
    let ch = ChapterInfo {
        chapter_id: "c1".into(),
        volume: "1".into(),
        number: "2".into(),
        name: "Пролог".into(),
        team: "Team".into(),
        branch_id: Some("b1".into()),
        paid: true,
    };
    let v = serde_json::to_value(&ch).expect("сериализуется");
    for k in [
        "chapter_id",
        "volume",
        "number",
        "name",
        "team",
        "branch_id",
        "paid", // Тайтл не даёт выбрать платную главу (S2, этап B)
    ] {
        assert!(keys(&v).iter().any(|x| x == k), "нет поля {k}");
    }
    let back: ChapterInfo = serde_json::from_value(v).expect("разбор обратно");
    assert_eq!(back.label(), "Том 1 Глава 2 — Пролог");
    assert_eq!(back.branch_id.as_deref(), Some("b1"));
    assert!(back.paid);
}

#[test]
fn search_response_shape_matches_frontend() {
    let resp = mangadl_tauri_lib::commands::SearchResponse {
        titles: vec![sample_title()],
        errors: vec![("mangadex".to_string(), "HTTP 400".to_string()).into()],
    };
    let v = serde_json::to_value(&resp).expect("сериализуется");
    for k in ["titles", "errors"] {
        assert!(keys(&v).iter().any(|x| x == k), "нет поля {k}");
    }
    // Ошибки источников — именованные объекты, не кортежи.
    assert_eq!(v["errors"][0]["source_id"], "mangadex");
    assert_eq!(v["errors"][0]["message"], "HTTP 400");
}

#[test]
fn progress_event_shape_matches_frontend() {
    let ev = mangadl_tauri_lib::commands::ProgressEvent {
        message: "⬇ Глава 1".into(),
        chapters_done: 0,
        chapters_total: 3,
        pages_done: 5,
        pages_total: 40,
    };
    let v = serde_json::to_value(&ev).expect("сериализуется");
    for k in [
        "message",
        "chapters_done",
        "chapters_total",
        "pages_done",
        "pages_total",
    ] {
        assert!(keys(&v).iter().any(|x| x == k), "нет поля {k}");
    }
}

#[test]
fn download_report_and_job_opts_match_frontend() {
    // Отчёт: Downloads.svelte читает счётчики/ошибки/папку.
    let report = mangadl_core::service::DownloadReport {
        manga_title: "Берсерк".into(),
        chapters_done: 2,
        output_dir: "Берсерк/senkuro".into(),
        ..Default::default()
    };
    let v = serde_json::to_value(&report).expect("сериализуется");
    for k in [
        "manga_title",
        "chapters_done",
        "chapters_failed",
        "chapters_locked",
        "chapters_unreleased",
        "chapters_skipped",
        "errors",
        "output_dir",
        "cancelled",
        // Пауза после главы (D44/Q-S2-7): остаток фронт ставит в начало очереди.
        "paused",
        "chapters_remaining",
    ] {
        assert!(keys(&v).iter().any(|x| x == k), "нет поля {k}");
    }
    // Опции: фронт шлёт snake_case; пропуски -> дефолты v2 (CBZ выкл);
    // старое поле convert игнорируется без ошибки разбора.
    let opts: mangadl_core::service::JobOpts =
        serde_json::from_str(r#"{"convert":true}"#).expect("разбор");
    assert!(!opts.make_cbz_files && opts.skip_existing);
    let opts: mangadl_core::service::JobOpts =
        serde_json::from_str(r#"{"make_cbz_files":true}"#).expect("разбор");
    assert!(opts.make_cbz_files);
}

// ---------- Контракт библиотеки/читалки (Ф2) ----------

#[test]
fn library_title_shape_matches_frontend() {
    // Library.svelte читает meta/state/chapters; Reader — key/dir/pages.
    let detail = mangadl_tauri_lib::commands::LibraryTitleDetail {
        meta: Some(mangadl_core::MangaMeta::new("Берсерк")),
        state: mangadl_core::TitleState::default(),
        chapters: vec![],
    };
    let v = serde_json::to_value(&detail).expect("сериализуется");
    for k in ["meta", "state", "chapters"] {
        assert!(keys(&v).iter().any(|x| x == k), "нет поля {k}");
    }
    // state: формы, которые читает фронт (read/bookmarks/progress/reader).
    for k in ["tracked", "progress", "read", "bookmarks", "reader"] {
        assert!(keys(&v["state"]).iter().any(|x| x == k), "нет поля {k}");
    }
}

#[test]
fn reader_pages_shape_matches_frontend() {
    let resp = mangadl_tauri_lib::commands::ReaderPages {
        pages: vec!["C:/x/Library/T/Глава 1/001.jpg".into()],
        webtoon: true,
    };
    let v = serde_json::to_value(&resp).expect("сериализуется");
    for k in ["pages", "webtoon"] {
        assert!(keys(&v).iter().any(|x| x == k), "нет поля {k}");
    }
}

#[test]
fn state_patch_accepts_partial_frontend_payload() {
    // Фронт шлёт частичный патч (только изменённое поле) — остальное дефолты.
    let patch: mangadl_core::TitleState =
        serde_json::from_str(r#"{"progress":{"chapter":"1-5","page":12,"updated_at":100}}"#)
            .expect("разбор частичного патча");
    assert_eq!(patch.progress.as_ref().unwrap().page, 12);
    assert!(patch.read.is_empty() && patch.bookmarks.is_empty());
    // Патч читалки с режимом (запоминание ручного выбора).
    let patch: mangadl_core::TitleState = serde_json::from_str(
        r#"{"reader":{"rtl":true,"mirror":false,"mode":"scroll","updated_at":100}}"#,
    )
    .expect("разбор reader-патча");
    assert_eq!(patch.reader.unwrap().mode, "scroll");
}

#[cfg(feature = "devtools")]
#[test]
fn login_urls_reference_known_sources() {
    // Каждый источник с окном логина должен быть в реестре, а URL —
    // https (порт LOGIN_URLS из token_window.py; фронт зовёт open_login по id).
    let ids: std::collections::HashSet<&str> = mangadl_core::registry::source_meta()
        .into_iter()
        .map(|m| m.id)
        .collect();
    for (id, url) in mangadl_tauri_lib::token_capture::LOGIN_URLS {
        assert!(
            ids.contains(id),
            "login-источник {id} отсутствует в реестре"
        );
        assert!(url.starts_with("https://"), "{id}: URL логина не https");
    }
    // login_sources() отдаёт ровно эти id (фронт рисует по ним кнопки).
    assert_eq!(
        mangadl_tauri_lib::token_capture::login_sources().len(),
        mangadl_tauri_lib::token_capture::LOGIN_URLS.len()
    );
}

#[cfg(feature = "devtools")]
#[test]
fn record_response_shape_matches_panel() {
    let resp = mangadl_tauri_lib::RecordResponse {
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

#[test]
fn tracker_and_export_shapes_match_cabinet() {
    // Кабинет читает ровно эти поля (Cabinet.svelte).
    let status = mangadl_tauri_lib::commands::TrackerStatus {
        running: false,
        last_run: Some(1),
        reports: vec![mangadl_core::tracker::TrackReport {
            dir: "Тайтл".into(),
            title: "Тайтл".into(),
            new_chapters: 2,
            downloaded: 1,
            errors: vec!["bad: сайт лежит".into()],
        }],
    };
    let v = serde_json::to_value(&status).expect("сериализуется");
    for k in ["running", "last_run", "reports"] {
        assert!(keys(&v).iter().any(|x| x == k), "нет поля {k}");
    }
    for k in ["dir", "title", "new_chapters", "downloaded", "errors"] {
        assert!(
            keys(&v["reports"][0]).iter().any(|x| x == k),
            "нет поля {k}"
        );
    }

    // Файл экспорта: формат из ТЗ («Экспорт состояния»).
    let file = mangadl_core::library::ExportFile {
        version: 1,
        exported_at: 1,
        titles: vec![mangadl_core::library::ExportEntry {
            manga: mangadl_core::MangaMeta::new("Тайтл"),
            state: mangadl_core::TitleState::default(),
        }],
    };
    let v = serde_json::to_value(&file).expect("сериализуется");
    for k in ["version", "exported_at", "titles"] {
        assert!(keys(&v).iter().any(|x| x == k), "нет поля {k}");
    }
    for k in ["manga", "state"] {
        assert!(keys(&v["titles"][0]).iter().any(|x| x == k), "нет поля {k}");
    }

    // Отчёт импорта — фронт показывает merged/created/errors.
    let report = mangadl_core::library::ImportReport::default();
    let v = serde_json::to_value(&report).expect("сериализуется");
    for k in ["merged", "created", "errors"] {
        assert!(keys(&v).iter().any(|x| x == k), "нет поля {k}");
    }
}

#[test]
fn top_cache_shape_matches_top100_page() {
    // Страница «Топ-100» читает ровно эти поля (Top100.svelte).
    let cache = mangadl_tauri_lib::commands::TopCache {
        version: 1,
        updated_at: 1,
        entries: vec![mangadl_core::top::TopEntry {
            title: "Берсерк".into(),
            norm_title: "берсерк".into(),
            cover: "https://c/1.jpg".into(),
            score: 9.1,
            votes: 4000,
            sites: std::collections::BTreeMap::from([(
                "mangalib".into(),
                mangadl_core::top::SiteScore {
                    rating10: 9.5,
                    votes: 4000,
                    url: "https://mangalib.me/ru/manga/berserk".into(),
                },
            )]),
            adult: None,
        }],
        errors: vec![],
    };
    let v = serde_json::to_value(&cache).expect("сериализуется");
    for k in ["version", "updated_at", "entries", "errors"] {
        assert!(keys(&v).iter().any(|x| x == k), "нет поля {k}");
    }
    for k in ["title", "cover", "score", "votes", "sites"] {
        assert!(
            keys(&v["entries"][0]).iter().any(|x| x == k),
            "нет поля {k}"
        );
    }
    for k in ["rating10", "votes", "url"] {
        assert!(
            keys(&v["entries"][0]["sites"]["mangalib"])
                .iter()
                .any(|x| x == k),
            "нет поля {k}"
        );
    }
    // Кэш круговой: то, что записали, прочитается top_get.
    let raw = serde_json::to_vec(&cache).unwrap();
    let back: mangadl_tauri_lib::commands::TopCache = serde_json::from_slice(&raw).unwrap();
    assert_eq!(back.entries.len(), 1);
}

#[test]
fn restore_plan_shape_matches_cabinet() {
    // Кабинет кладёт jobs в очередь как задачи download_chapters —
    // эти поля должны совпадать с аргументами команды.
    let plan = mangadl_tauri_lib::commands::RestorePlan {
        jobs: vec![mangadl_core::tracker::RestoreJob {
            source_id: "remanga".into(),
            manga_id: "solo-leveling_".into(),
            title: "Поднятие уровня в одиночку".into(),
            cover_url: "https://c/1.jpg".into(),
            chapters: vec![mangadl_core::ChapterInfo::default()],
        }],
        errors: vec!["bad: сайт лежит".into()],
    };
    let v = serde_json::to_value(&plan).expect("сериализуется");
    for k in ["jobs", "errors"] {
        assert!(keys(&v).iter().any(|x| x == k), "нет поля {k}");
    }
    for k in ["source_id", "manga_id", "title", "cover_url", "chapters"] {
        assert!(keys(&v["jobs"][0]).iter().any(|x| x == k), "нет поля {k}");
    }
}

#[test]
fn inventory_record_shape() {
    use mangadl_core::inventory::{AutoMode, Inventory};
    let v = serde_json::to_value(Inventory::from_keys(["-1", "-2", "-2.5"])).unwrap();
    assert_eq!(
        v,
        serde_json::json!({"count": 3, "vols": {"": {"runs": [[1, 2]], "other": ["2.5"]}}})
    );
    assert_eq!(serde_json::to_value(AutoMode::Notify).unwrap(), "notify");
}

#[test]
fn remote_command_shape() {
    use mangadl_core::remote::{RemoteCommand, Select};
    let raw = r#"{"target":"d2","from":"d1","uid":"u","title":"T","source_id":"mangalib",
                  "manga_id":"1","select":{"kind":"keys","keys":["-1"]},"created_at":5}"#;
    let c: RemoteCommand = serde_json::from_str(raw).expect("фронт шлёт такую форму");
    assert_eq!(
        c.select,
        Select::Keys {
            keys: vec!["-1".into()]
        }
    );
    assert_eq!(c.branch_id, None);
}

#[cfg(not(any(target_os = "android", target_os = "ios")))]
#[test]
fn notify_note_accepts_front_payload() {
    let n: mangadl_tauri_lib::notify::Note =
        serde_json::from_str(r#"{"title":"Скачано","body":"42 гл."}"#).unwrap();
    assert_eq!(n.route, None);
}

#[cfg(not(any(target_os = "android", target_os = "ios")))]
#[test]
fn update_status_shape() {
    let v = serde_json::to_value(mangadl_tauri_lib::updater::UpdateStatus::default()).unwrap();
    for k in [
        "current",
        "available",
        "notes",
        "checked_at",
        "error",
        "configured",
    ] {
        assert!(v.get(k).is_some(), "нет поля {k}");
    }
}

/// Формы IPC S1 (таблица «Формы IPC S1» в плане S1): по ним S2 строит фейк.
#[test]
fn s1_shapes_match_frontend() {
    use mangadl_sync::ipc::*;
    use serde_json::json;
    let st = AuthStatus {
        signed_in: true,
        user: Some(mangadl_sync::UserInfo {
            id: "u".into(),
            nick: None,
        }),
        nick: None,
        server: "http://x".into(),
        last_sync: Some(1),
        pending: 2,
        email: Some("k@x.io".into()),
        server_source: "built".into(),
        google_configured: true,
    };
    assert_eq!(
        serde_json::to_value(&st).unwrap(),
        json!({"signed_in": true, "user": {"id": "u", "nick": null}, "nick": null,
               "server": "http://x", "last_sync": 1, "pending": 2, "email": "k@x.io",
               "server_source": "built", "google_configured": true})
    );
    let done = SyncDone {
        pulled: 1,
        pushed: 2,
        error: None,
    };
    assert_eq!(
        serde_json::to_value(done).unwrap(),
        json!({"pulled": 1, "pushed": 2, "error": null})
    );
    let auth = AuthDone {
        ok: true,
        error: None,
        needs_nick: true,
    };
    assert_eq!(
        serde_json::to_value(auth).unwrap(),
        json!({"ok": true, "error": null, "needs_nick": true})
    );
    assert_eq!(
        serde_json::to_value(V2Summary::default()).unwrap(),
        json!({"titles": 0, "read": 0, "bookmarks": 0, "logins": 0, "settings": 0,
               "tracked": 0, "sites": [], "path": "", "last_used_ms": null})
    );
    let h = HistoryItem {
        key: "k".into(),
        value: json!({"q": "x"}),
        updated_at: 1,
    };
    assert_eq!(
        serde_json::to_value(h).unwrap(),
        json!({"key": "k", "value": {"q": "x"}, "updated_at": 1})
    );
    let k: HistoryKind = serde_json::from_str("\"recent\"").unwrap();
    assert_eq!(k, HistoryKind::Recent);
    assert_eq!(
        serde_json::to_value(NickCheck {
            available: false,
            error: Some("этот ник уже занят".into()),
        })
        .unwrap(),
        json!({"available": false, "error": "этот ник уже занят"})
    );
    let ts = TokenSource {
        source_id: "mangalib".into(),
        origin: TokenOrigin::Master,
        device_local: false,
    };
    assert_eq!(
        serde_json::to_value(ts).unwrap(),
        json!({"source_id": "mangalib", "origin": "master"})
    );
    // Вход только на этом устройстве (ReadManga) — флаг есть только у таких.
    let rm = TokenSource {
        source_id: "readmanga".into(),
        origin: TokenOrigin::Personal,
        device_local: true,
    };
    assert_eq!(
        serde_json::to_value(rm).unwrap(),
        json!({"source_id": "readmanga", "origin": "personal", "device_local": true})
    );
    assert_eq!(
        serde_json::to_value(TokenOrigin::None).unwrap(),
        json!("none")
    );
    assert_eq!(ERR_NOT_SIGNED_IN, "not_signed_in");
}

#[test]
fn disk_free_reports_space_even_for_missing_folder() {
    // Онбординг показывает «Свободно N ГБ» для папки, которой ещё может не быть.
    let tmp = std::env::temp_dir();
    let free =
        mangadl_tauri_lib::commands::disk_free(tmp.display().to_string()).expect("есть место");
    assert!(free > 0);
    let missing = tmp.join("mangadl-нет-такой-папки").join("глубже");
    assert_eq!(
        mangadl_tauri_lib::commands::disk_free(missing.display().to_string()).map(|f| f > 0),
        Ok(true)
    );
}

/// D65 п.3: `library_delete_title { outputRoot, dir }` — фронт шлёт имя папки
/// из library_list; удаляется только она, выход за Library/ — ошибка.
#[tokio::test]
async fn library_delete_title_removes_only_title_folder() {
    use mangadl_tauri_lib::commands::library_delete_title;
    let tmp = tempfile::tempdir().unwrap();
    let root = tmp.path().display().to_string();
    let title = tmp
        .path()
        .join("Library")
        .join("Берсерк")
        .join("Том 1 Глава 1");
    std::fs::create_dir_all(&title).unwrap();
    std::fs::write(title.join("001.jpg"), b"x").unwrap();
    for bad in ["..", "../Library", "Берсерк/Том 1 Глава 1"] {
        assert!(
            library_delete_title(root.clone(), bad.into())
                .await
                .is_err(),
            "{bad}"
        );
    }
    assert!(title.exists());
    library_delete_title(root.clone(), "Берсерк".into())
        .await
        .expect("удаляется");
    assert!(!tmp.path().join("Library").join("Берсерк").exists());
    assert!(tmp.path().join("Library").exists());
}

/// Имена команд S1 — те, по которым S2 строит фейк (таблица в плане S1).
#[test]
fn s1_commands_are_registered() {
    let want = [
        "auth_status",
        "auth_login",
        "auth_cancel",
        "auth_logout",
        "set_nick",
        "nick_check",
        "sync_now",
        "set_output_root",
        "import_v2_scan",
        "import_v2_apply",
        "import_v2_file",
        "history_push",
        "history_list",
        "history_remove",
        "history_clear",
        "settings_get",
        "settings_patch",
        "token_sources",
        "state_by_uid",
        "titles_without_dir",
        "state_patch_uid",
        "remove_bookmark_uid",
        "title_forget",
    ];
    assert_eq!(mangadl_tauri_lib::S1_COMMANDS, want);
}

/// `title_forget { uid }` → null; без входа — `not_signed_in`, как у
/// остальных команд аккаунта.
#[test]
fn title_forget_requires_sign_in() {
    use mangadl_tauri_lib::commands_s1::title_forget;
    assert_eq!(
        title_forget("u1".into()),
        Err(mangadl_sync::ipc::ERR_NOT_SIGNED_IN.to_string())
    );
}

/// D60: формы команд для тайтлов без папки на этом ПК (S2 подключает фейк).
#[test]
fn d60_uid_shapes_match_frontend() {
    use mangadl_sync::ipc::{RemoteTitle, TitleMeta, UidState};
    use serde_json::json;
    let st = UidState {
        uid: "u1".into(),
        state: mangadl_core::TitleState::default(),
        meta: Some(TitleMeta {
            title: "Берсерк".into(),
            cover_url: "c".into(),
            sources: [("mangalib".to_string(), "1".to_string())].into(),
            adult: false,
        }),
    };
    let v = serde_json::to_value(&st).unwrap();
    assert_eq!(
        v["meta"],
        json!({"title": "Берсерк", "cover_url": "c", "sources": {"mangalib": "1"}, "adult": false})
    );
    assert_eq!(v["uid"], "u1");
    // state — ровно та же форма, что у state_get.
    assert_eq!(
        v["state"],
        serde_json::to_value(mangadl_core::TitleState::default()).unwrap()
    );
    let r = RemoteTitle {
        uid: "u1".into(),
        title: "Берсерк".into(),
        cover_url: "c".into(),
        adult: false,
        tracked: true,
        progress: Some(mangadl_core::library::Progress {
            chapter: "1-3".into(),
            page: 7,
            updated_at: 5,
        }),
        updated_at: 5000,
    };
    assert_eq!(
        serde_json::to_value(r).unwrap(),
        json!({"uid": "u1", "title": "Берсерк", "cover_url": "c", "adult": false, "tracked": true,
               "progress": {"chapter": "1-3", "page": 7, "updated_at": 5}, "updated_at": 5000})
    );
}

/// D65: строка `login_check`/`login_states`/`login://state` — плоская, как
/// `LoginRow` во фронте (ui/src/ipc/types.ts).
#[test]
fn login_row_shape_matches_frontend() {
    use mangadl_core::login::{LoginState, LOGIN_SITES};
    use mangadl_tauri_lib::logins::{login_states, LoginRow};
    use serde_json::json;
    let row = |state| LoginRow {
        source_id: "mangalib".into(),
        state,
        checked_at: 5,
    };
    assert_eq!(
        serde_json::to_value(row(LoginState::Valid {
            account: Some("neko".into())
        }))
        .unwrap(),
        json!({"source_id": "mangalib", "state": "valid", "account": "neko", "checked_at": 5})
    );
    assert_eq!(
        serde_json::to_value(row(LoginState::Unknown {
            reason: "сеть".into()
        }))
        .unwrap(),
        json!({"source_id": "mangalib", "state": "unknown", "reason": "сеть", "checked_at": 5})
    );
    for (st, tag) in [
        (LoginState::Expired, "expired"),
        (LoginState::Missing, "missing"),
        (LoginState::NotNeeded, "not_needed"),
    ] {
        let v = serde_json::to_value(row(st)).unwrap();
        assert_eq!(v["state"], tag);
        let back: LoginRow = serde_json::from_value(v).unwrap();
        assert_eq!(back.checked_at, 5);
    }
    // Строка на каждый сайт реестра; сайтам без входа — not_needed сразу.
    // Конфиг — во временной папке, чтобы не читать login_state.json пользователя.
    let tmp = tempfile::tempdir().unwrap().keep();
    mangadl_core::tokens::set_config_dir(tmp);
    let all = login_states();
    assert_eq!(all.len(), mangadl_core::registry::source_meta().len());
    for r in all
        .iter()
        .filter(|r| !LOGIN_SITES.contains(&r.source_id.as_str()))
    {
        assert_eq!(r.state, LoginState::NotNeeded, "{}", r.source_id);
    }
}

/// Перенос библиотеки: `library_move_plan { from, to }` → план для диалога,
/// `library_move` → отчёт, событие `library://move` — прогресс (types.ts).
#[test]
fn library_move_shapes_match_frontend() {
    use mangadl_core::library_move::{MoveProgress, MoveReport};
    let tmp = tempfile::tempdir().unwrap();
    let from = tmp.path().join("old");
    let page = from.join("Library").join("Берсерк").join("Глава 1");
    std::fs::create_dir_all(&page).unwrap();
    std::fs::write(page.join("001.jpg"), b"abc").unwrap();
    let to = tmp.path().join("new").display().to_string();
    let from = from.display().to_string();
    let plan = mangadl_tauri_lib::library_move::plan_data(&from, &to).expect("план");
    let v = serde_json::to_value(&plan).unwrap();
    assert_eq!(
        keys(&v),
        ["titles", "files", "bytes", "needs_copy", "free_bytes"]
    );
    assert_eq!(
        (v["titles"].as_u64(), v["bytes"].as_u64()),
        (Some(1), Some(3))
    );
    assert!(v["free_bytes"].as_u64().is_some());
    // Внутрь самой себя — понятная ошибка, а не паника.
    let nested = format!("{from}/Library");
    assert!(mangadl_tauri_lib::library_move::plan_data(&from, &nested)
        .unwrap_err()
        .contains("внутрь"));

    let v = serde_json::to_value(MoveProgress::default()).unwrap();
    assert_eq!(
        keys(&v),
        [
            "done_bytes",
            "total_bytes",
            "done_files",
            "total_files",
            "current"
        ]
    );
    let v = serde_json::to_value(MoveReport::default()).unwrap();
    assert_eq!(
        keys(&v),
        [
            "renamed",
            "titles",
            "files",
            "bytes",
            "skipped",
            "conflicts",
            "kept",
            "cleanup_errors"
        ]
    );
}
