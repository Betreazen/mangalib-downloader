//! Трекер (Ф3): diff новых глав с диском, автодокачка с лучшего источника,
//! сбойный сайт/тайтл не рвёт обход (AC Ф3).

use async_trait::async_trait;
use mangadl_core::error::SourceError;
use mangadl_core::library::{Library, TitleState, Tracked};
use mangadl_core::source::{ChapterInfo, MangaSource, PageInfo, SearchResult};
use mangadl_core::storage::FsStorage;
use mangadl_core::tracker::{self, TrackAction, TrackOpts};
use wiremock::matchers::{method, path};
use wiremock::{Mock, MockServer, ResponseTemplate};

/// Фейковый источник: главы тома 1 по списку номеров; страницы — с wiremock.
struct FakeSource {
    id: &'static str,
    chapters: Vec<&'static str>,
    page_url: String,
    fail: bool,
}

#[async_trait]
impl MangaSource for FakeSource {
    fn id(&self) -> &'static str {
        self.id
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

    async fn get_chapters(&self, _m: &str) -> Result<Vec<ChapterInfo>, SourceError> {
        if self.fail {
            return Err(SourceError::Http(self.id.into(), "сайт лежит".into()));
        }
        Ok(self.chapters.iter().map(|n| chapter(n)).collect())
    }

    async fn get_pages(
        &self,
        _m: &str,
        _chapter: &ChapterInfo,
    ) -> Result<Vec<PageInfo>, SourceError> {
        Ok(vec![PageInfo {
            index: 1,
            url: self.page_url.clone(),
            headers: Default::default(),
            ..Default::default()
        }])
    }
}

fn chapter(num: &str) -> ChapterInfo {
    ChapterInfo {
        chapter_id: num.into(),
        volume: "1".into(),
        number: num.into(),
        ..Default::default()
    }
}

fn png_bytes() -> Vec<u8> {
    let mut buf = std::io::Cursor::new(Vec::new());
    image::DynamicImage::new_rgb8(4, 4)
        .write_to(&mut buf, image::ImageFormat::Png)
        .expect("png пишется");
    buf.into_inner()
}

async fn png_server() -> MockServer {
    let server = MockServer::start().await;
    Mock::given(method("GET"))
        .and(path("/page.png"))
        .respond_with(ResponseTemplate::new(200).set_body_bytes(png_bytes()))
        .mount(&server)
        .await;
    server
}

/// Тайтл: manga.json c источниками, скачанная глава 1, тумблер tracked.
fn setup_title(lib: &Library, title: &str, sources: &[(&str, &str)], tracked: bool) {
    for (sid, mid) in sources {
        lib.ensure_title(title, sid, mid, "", None).unwrap();
    }
    let ch = lib.title_dir(title).join("Том 1 Глава 1");
    std::fs::create_dir_all(&ch).unwrap();
    std::fs::write(ch.join("001.jpg"), b"x").unwrap();
    let patch = TitleState {
        tracked: Some(Tracked {
            value: tracked,
            updated_at: 1,
        }),
        ..Default::default()
    };
    lib.write_state(title, &patch).unwrap();
}

#[tokio::test]
async fn downloads_new_chapters_from_best_source_despite_failing_one() {
    let server = png_server().await;
    let page_url = format!("{}/page.png", server.uri());
    let tmp = tempfile::tempdir().unwrap();
    let lib = Library::new(tmp.path());
    let storage = FsStorage::new(tmp.path());
    setup_title(&lib, "Тайтл", &[("good", "m1"), ("bad", "m2")], true);

    let make = move |id: &str| -> Option<Box<dyn MangaSource>> {
        match id {
            "good" => Some(Box::new(FakeSource {
                id: "good",
                chapters: vec!["1", "2", "3"],
                page_url: page_url.clone(),
                fail: false,
            })),
            "bad" => Some(Box::new(FakeSource {
                id: "bad",
                chapters: vec![],
                page_url: String::new(),
                fail: true,
            })),
            _ => None,
        }
    };

    let reports = tracker::check_all(&make, &lib, &storage, &TrackOpts::default()).await;
    assert_eq!(reports.len(), 1);
    let r = &reports[0];
    assert_eq!(r.title, "Тайтл");
    // Глава 1 уже на диске -> новых две; сбой «bad» — в errors, но не прерывает.
    assert_eq!(r.new_chapters, 2, "{:?}", r.errors);
    assert_eq!(r.downloaded, 2, "{:?}", r.errors);
    assert!(r.errors.iter().any(|e| e.contains("bad")));
    let root = lib.title_dir("Тайтл");
    assert!(root.join("Том 1 Глава 2/001.jpg").exists());
    assert!(root.join("Том 1 Глава 3/001.jpg").exists());
    // Источник докачанных глав записан в manga.json.
    let meta = lib.read_meta("Тайтл").unwrap();
    assert_eq!(meta.chapter_sources["1-2"], "good");
}

#[tokio::test]
async fn untracked_titles_are_skipped() {
    let server = png_server().await;
    let page_url = format!("{}/page.png", server.uri());
    let tmp = tempfile::tempdir().unwrap();
    let lib = Library::new(tmp.path());
    let storage = FsStorage::new(tmp.path());
    setup_title(&lib, "Слежу", &[("good", "m1")], true);
    setup_title(&lib, "Не слежу", &[("good", "m2")], false);

    let make = move |_: &str| -> Option<Box<dyn MangaSource>> {
        Some(Box::new(FakeSource {
            id: "good",
            chapters: vec!["1", "2"],
            page_url: page_url.clone(),
            fail: false,
        }))
    };

    let reports = tracker::check_all(&make, &lib, &storage, &TrackOpts::default()).await;
    assert_eq!(reports.len(), 1, "проверяются только tracked-тайтлы");
    assert_eq!(reports[0].title, "Слежу");
}

#[tokio::test]
async fn failing_title_does_not_stop_others() {
    let server = png_server().await;
    let page_url = format!("{}/page.png", server.uri());
    let tmp = tempfile::tempdir().unwrap();
    let lib = Library::new(tmp.path());
    let storage = FsStorage::new(tmp.path());
    // Скан идёт по алфавиту: сбойный «А…» раньше здорового «Б…».
    setup_title(&lib, "А-тайтл", &[("bad", "m1")], true);
    setup_title(&lib, "Б-тайтл", &[("good", "m2")], true);

    let make = move |id: &str| -> Option<Box<dyn MangaSource>> {
        match id {
            "good" => Some(Box::new(FakeSource {
                id: "good",
                chapters: vec!["1", "2"],
                page_url: page_url.clone(),
                fail: false,
            })),
            "bad" => Some(Box::new(FakeSource {
                id: "bad",
                chapters: vec![],
                page_url: String::new(),
                fail: true,
            })),
            _ => None,
        }
    };

    let reports = tracker::check_all(&make, &lib, &storage, &TrackOpts::default()).await;
    assert_eq!(reports.len(), 2, "сбойный тайтл не прерывает обход");
    let a = reports.iter().find(|r| r.title == "А-тайтл").unwrap();
    assert!(!a.errors.is_empty());
    assert_eq!(a.downloaded, 0);
    let b = reports.iter().find(|r| r.title == "Б-тайтл").unwrap();
    assert_eq!(b.downloaded, 1, "{:?}", b.errors);
}

// ---- v3 (S3 §6.3): «только сообщить», фильтр источников, подсказка сервера ----

/// Фабрика: «good» отдаёт главы 1–3, «bad» падает.
fn good_bad(page_url: String) -> impl Fn(&str) -> Option<Box<dyn MangaSource>> + Send + Sync {
    move |id: &str| -> Option<Box<dyn MangaSource>> {
        match id {
            "good" => Some(Box::new(FakeSource {
                id: "good",
                chapters: vec!["1", "2", "3"],
                page_url: page_url.clone(),
                fail: false,
            })),
            "bad" => Some(Box::new(FakeSource {
                id: "bad",
                chapters: vec![],
                page_url: String::new(),
                fail: true,
            })),
            _ => None,
        }
    }
}

#[tokio::test]
async fn notify_counts_new_chapters_but_does_not_download() {
    let server = png_server().await;
    let tmp = tempfile::tempdir().unwrap();
    let lib = Library::new(tmp.path());
    let storage = FsStorage::new(tmp.path());
    setup_title(&lib, "Тайтл", &[("good", "m1")], true);
    let make = good_bad(format!("{}/page.png", server.uri()));

    let opts = TrackOpts {
        action: TrackAction::Notify,
        ..Default::default()
    };
    let r = tracker::check_title(&make, &lib, &storage, "Тайтл", &opts).await;
    assert_eq!(r.new_chapters, 2, "{:?}", r.errors);
    assert_eq!(r.downloaded, 0);
    assert!(!lib.title_dir("Тайтл").join("Том 1 Глава 2").exists());
}

#[tokio::test]
async fn only_filter_skips_other_sources() {
    let server = png_server().await;
    let tmp = tempfile::tempdir().unwrap();
    let lib = Library::new(tmp.path());
    let storage = FsStorage::new(tmp.path());
    setup_title(&lib, "Тайтл", &[("good", "m1"), ("bad", "m2")], true);
    let make = good_bad(format!("{}/page.png", server.uri()));

    let only = |sid: &str| sid == "good";
    let opts = TrackOpts {
        only: Some(&only),
        ..Default::default()
    };
    let reports = tracker::check_all(&make, &lib, &storage, &opts).await;
    assert_eq!(reports[0].downloaded, 2, "{:?}", reports[0].errors);
    assert!(
        reports[0].errors.is_empty(),
        "«bad» не опрашивался: {:?}",
        reports[0].errors
    );

    // Все источники тайтла отфильтрованы — сайты не трогаются, новых нет.
    let none = |_: &str| false;
    let opts = TrackOpts {
        only: Some(&none),
        ..Default::default()
    };
    let r = tracker::check_title(&make, &lib, &storage, "Тайтл", &opts).await;
    assert_eq!((r.new_chapters, r.downloaded), (0, 0));
    assert!(r.errors.is_empty(), "{:?}", r.errors);
}

#[test]
fn pending_from_hint_returns_keys_missing_on_disk() {
    let tmp = tempfile::tempdir().unwrap();
    let lib = Library::new(tmp.path());
    setup_title(&lib, "Тайтл", &[("good", "m1")], true);
    // Глава 1-1 на диске; легаси-форма «1-2.0» канонизируется; дубль не повторяется.
    let keys: Vec<String> = ["1-1", "1-2.0", "1-2", "1-3"].map(String::from).into();
    assert_eq!(
        tracker::pending_from_hint(&lib, "Тайтл", &keys),
        vec!["1-2".to_string(), "1-3".to_string()]
    );
}

// ---- plan_restore (Ф5): докачка по chapter_sources ----

#[tokio::test]
async fn plan_restore_distributes_chapters_by_source_marks() {
    let server = png_server().await;
    let page_url = format!("{}/page.png", server.uri());
    let tmp = tempfile::tempdir().unwrap();
    let lib = Library::new(tmp.path());
    let _storage = FsStorage::new(tmp.path());
    // Заглушка после импорта: manga.json с двумя сайтами и метками глав,
    // на диске скачана только глава 1-1.
    setup_title(&lib, "Тайтл", &[("a", "m1"), ("b", "m2")], false);
    for (key, sid) in [("1-1", "a"), ("1-2", "a"), ("1-3", "b"), ("9-9", "a")] {
        lib.record_chapter_source("Тайтл", key, sid).unwrap();
    }

    let make = move |id: &str| -> Option<Box<dyn MangaSource>> {
        match id {
            // «a» знает главы 1..3, «b» — 1..3; глава 9-9 не существует нигде.
            "a" | "b" => Some(Box::new(FakeSource {
                id: if id == "a" { "a" } else { "b" },
                chapters: vec!["1", "2", "3"],
                page_url: page_url.clone(),
                fail: false,
            })),
            _ => None,
        }
    };

    let (jobs, errors) = tracker::plan_restore(&make, &lib, "Тайтл").await;
    assert_eq!(jobs.len(), 2, "{errors:?}");
    let a = jobs.iter().find(|j| j.source_id == "a").unwrap();
    let b = jobs.iter().find(|j| j.source_id == "b").unwrap();
    // 1-1 уже на диске; «a» докачивает только свою 1-2, «b» — свою 1-3.
    assert_eq!(a.manga_id, "m1");
    assert_eq!(a.chapters.len(), 1);
    assert_eq!(a.chapters[0].number, "2");
    assert_eq!(b.chapters.len(), 1);
    assert_eq!(b.chapters[0].number, "3");
    // Помеченная глава, которой нет на сайте, — warn, не молчание.
    assert!(errors.iter().any(|e| e.contains("9-9")));
}

#[tokio::test]
async fn plan_restore_failing_site_keeps_other_jobs() {
    let server = png_server().await;
    let page_url = format!("{}/page.png", server.uri());
    let tmp = tempfile::tempdir().unwrap();
    let lib = Library::new(tmp.path());
    setup_title(&lib, "Т", &[("bad", "m1"), ("good", "m2")], false);
    lib.record_chapter_source("Т", "1-2", "bad").unwrap();
    lib.record_chapter_source("Т", "1-3", "good").unwrap();

    let make = move |id: &str| -> Option<Box<dyn MangaSource>> {
        Some(Box::new(FakeSource {
            id: if id == "bad" { "bad" } else { "good" },
            chapters: vec!["1", "2", "3"],
            page_url: page_url.clone(),
            fail: id == "bad",
        }))
    };
    let (jobs, errors) = tracker::plan_restore(&make, &lib, "Т").await;
    assert_eq!(jobs.len(), 1, "сбой сайта не рвёт план: {errors:?}");
    assert_eq!(jobs[0].source_id, "good");
    assert!(errors.iter().any(|e| e.contains("bad")));
}

#[tokio::test]
async fn plan_restore_without_marks_falls_back_to_best() {
    let server = png_server().await;
    let page_url = format!("{}/page.png", server.uri());
    let tmp = tempfile::tempdir().unwrap();
    let lib = Library::new(tmp.path());
    // manga.json без chapter_sources (старый экспорт) — best-источник.
    setup_title(&lib, "Т", &[("few", "m1"), ("many", "m2")], false);

    let make = move |id: &str| -> Option<Box<dyn MangaSource>> {
        Some(Box::new(FakeSource {
            id: if id == "few" { "few" } else { "many" },
            chapters: if id == "few" {
                vec!["2"]
            } else {
                vec!["2", "3", "4"]
            },
            page_url: page_url.clone(),
            fail: false,
        }))
    };
    let (jobs, errors) = tracker::plan_restore(&make, &lib, "Т").await;
    assert_eq!(jobs.len(), 1, "{errors:?}");
    assert_eq!(jobs[0].source_id, "many", "best = максимум недостающих");
    assert_eq!(jobs[0].chapters.len(), 3);
}
