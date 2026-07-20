//! AC-4/DoD-3: оркестрация скачки глав (service.rs) — раскладка на диске
//! как у Python-версии: original/ + converted/ + CBZ, skip-existing, отчёт.

use std::sync::Mutex;

use async_trait::async_trait;
use mangadl_core::error::SourceError;
use mangadl_core::service::{download_chapters, unique_chapters, JobOpts};
use mangadl_core::source::{ChapterInfo, MangaSource, PageInfo, SearchResult};
use mangadl_core::storage::FsStorage;
use wiremock::matchers::{method, path};
use wiremock::{Mock, MockServer, ResponseTemplate};

/// Фейковый источник: страницы указывают на wiremock; глава «13» — платная.
struct FakeSource {
    page_url: String,
}

#[async_trait]
impl MangaSource for FakeSource {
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
        unreachable!("в тесте сервиса поиск не нужен")
    }

    async fn get_chapters(&self, _m: &str) -> Result<Vec<ChapterInfo>, SourceError> {
        unreachable!("главы передаются с фронта")
    }

    async fn get_pages(
        &self,
        _m: &str,
        chapter: &ChapterInfo,
    ) -> Result<Vec<PageInfo>, SourceError> {
        if chapter.number == "13" {
            return Err(SourceError::Locked("глава 13".into()));
        }
        Ok(vec![PageInfo {
            index: 1,
            url: self.page_url.clone(),
            headers: Default::default(),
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

/// Валидный крошечный PNG (4x4) — конвертация в JPEG должна пройти.
fn png_bytes() -> Vec<u8> {
    let mut buf = std::io::Cursor::new(Vec::new());
    image::DynamicImage::new_rgb8(4, 4)
        .write_to(&mut buf, image::ImageFormat::Png)
        .expect("png пишется");
    buf.into_inner()
}

#[tokio::test]
async fn python_disk_layout_with_convert_and_cbz() {
    let server = MockServer::start().await;
    Mock::given(method("GET"))
        .and(path("/page.png"))
        .respond_with(ResponseTemplate::new(200).set_body_bytes(png_bytes()))
        .mount(&server)
        .await;

    let src = FakeSource {
        page_url: format!("{}/page.png", server.uri()),
    };
    let tmp = tempfile::tempdir().unwrap();
    let storage = FsStorage::new(tmp.path());
    let events = Mutex::new(Vec::new());
    let progress = |msg: &str, ch: usize, total: usize, _pd: usize, _pt: usize| {
        events.lock().unwrap().push((msg.to_string(), ch, total));
    };

    let chapters = [chapter("1"), chapter("13"), chapter("2")];
    let report = download_chapters(
        &src,
        "Берсерк: Тест?",
        "id",
        &chapters,
        &storage,
        &JobOpts::default(),
        Some(&progress),
        None,
    )
    .await;

    assert_eq!(report.chapters_done, 2, "{:?}", report.errors);
    assert_eq!(report.chapters_locked, 1);
    assert!(!report.cancelled);
    // safe_name в пути тайтла: «Берсерк: Тест?» -> «Берсерк_ Тест_».
    let root = tmp.path().join("Берсерк_ Тест_/fake");
    assert_eq!(report.output_dir, "Берсерк_ Тест_/fake");
    // DoD-3: original/ + converted/ (jpg) + оба CBZ рядом с папкой главы.
    assert!(root.join("Том 1 Глава 1/original/001.png").exists());
    assert!(root.join("Том 1 Глава 1/converted/001.jpg").exists());
    assert!(root.join("Том 1 Глава 1 [original].cbz").exists());
    assert!(root.join("Том 1 Глава 1 [converted].cbz").exists());
    assert!(root.join("Том 1 Глава 2 [original].cbz").exists());
    // Прогресс шёл и дошёл до финала последней главы.
    {
        let events = events.lock().unwrap();
        assert!(events.iter().any(|(m, ..)| m.contains("готова")));
        assert!(events.iter().any(|(m, ..)| m.contains("платная")));
    }

    // Повторный запуск: всё уже на диске -> skip-existing.
    let report2 = download_chapters(
        &src,
        "Берсерк: Тест?",
        "id",
        &[chapter("1"), chapter("2")],
        &storage,
        &JobOpts::default(),
        None,
        None,
    )
    .await;
    assert_eq!(report2.chapters_skipped, 2);
    assert_eq!(report2.chapters_done, 0);
}

#[tokio::test]
async fn cancel_stops_between_chapters() {
    let server = MockServer::start().await;
    Mock::given(method("GET"))
        .and(path("/page.png"))
        .respond_with(ResponseTemplate::new(200).set_body_bytes(png_bytes()))
        .mount(&server)
        .await;
    let src = FakeSource {
        page_url: format!("{}/page.png", server.uri()),
    };
    let tmp = tempfile::tempdir().unwrap();
    let storage = FsStorage::new(tmp.path());

    // Отмена срабатывает сразу — ни одна глава не качается.
    let cancel = || true;
    let report = download_chapters(
        &src,
        "T",
        "id",
        &[chapter("1"), chapter("2")],
        &storage,
        &JobOpts::default(),
        None,
        Some(&cancel),
    )
    .await;
    assert!(report.cancelled);
    assert_eq!(report.chapters_done, 0);
    assert!(report.errors.iter().any(|e| e.contains("Отменено")));
}

#[tokio::test]
async fn convert_off_skips_converted_dir() {
    let server = MockServer::start().await;
    Mock::given(method("GET"))
        .and(path("/page.png"))
        .respond_with(ResponseTemplate::new(200).set_body_bytes(png_bytes()))
        .mount(&server)
        .await;
    let src = FakeSource {
        page_url: format!("{}/page.png", server.uri()),
    };
    let tmp = tempfile::tempdir().unwrap();
    let storage = FsStorage::new(tmp.path());

    let opts = JobOpts {
        convert: false,
        ..Default::default()
    };
    let report = download_chapters(
        &src,
        "T",
        "id",
        &[chapter("1")],
        &storage,
        &opts,
        None,
        None,
    )
    .await;
    assert_eq!(report.chapters_done, 1, "{:?}", report.errors);
    let root = tmp.path().join("T/fake");
    assert!(root.join("Том 1 Глава 1/original/001.png").exists());
    assert!(!root.join("Том 1 Глава 1/converted").exists());
    assert!(root.join("Том 1 Глава 1 [original].cbz").exists());
    assert!(!root.join("Том 1 Глава 1 [converted].cbz").exists());
}

#[test]
fn unique_chapters_dedupes_branches() {
    let mut a = chapter("1");
    a.branch_id = Some("x".into());
    let mut b = chapter("1");
    b.branch_id = Some("y".into());
    let uniq = unique_chapters(&[a, b, chapter("2")]);
    assert_eq!(uniq.len(), 2);
    assert_eq!(uniq[0].branch_id.as_deref(), Some("x"));
}
