//! Оркестрация скачки глав (service.rs) — раскладка v2:
//! Library/<Тайтл>/<Глава>/NNN.jpg (канонический JPEG) + manga.json,
//! CBZ по опции, skip-existing, докачка со второго источника, отчёт.

use std::sync::Mutex;

use async_trait::async_trait;
use mangadl_core::error::SourceError;
use mangadl_core::library::Library;
use mangadl_core::service::{download_chapters, unique_chapters, JobOpts, MangaRef};
use mangadl_core::source::{ChapterInfo, MangaSource, PageInfo, SearchResult};
use mangadl_core::storage::FsStorage;
use wiremock::matchers::{method, path};
use wiremock::{Mock, MockServer, ResponseTemplate};

/// Фейковый источник: страницы указывают на wiremock; глава «13» — платная.
struct FakeSource {
    id: &'static str,
    page_url: String,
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

fn manga<'a>(title: &'a str) -> MangaRef<'a> {
    MangaRef {
        title,
        manga_id: "id",
        cover_url: "https://c/cover.jpg",
        adult: None,
    }
}

/// Валидный крошечный PNG (4x4) — канонизация в JPEG должна пройти.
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

fn src(server: &MockServer, id: &'static str) -> FakeSource {
    FakeSource {
        id,
        page_url: format!("{}/page.png", server.uri()),
    }
}

#[tokio::test]
async fn library_layout_canonical_jpeg_and_manga_json() {
    let server = png_server().await;
    let tmp = tempfile::tempdir().unwrap();
    let storage = FsStorage::new(tmp.path());
    let library = Library::new(tmp.path());
    let events = Mutex::new(Vec::new());
    let progress = |msg: &str, ch: usize, total: usize, _pd: usize, _pt: usize| {
        events.lock().unwrap().push((msg.to_string(), ch, total));
    };

    let chapters = [chapter("1"), chapter("13"), chapter("2")];
    let report = download_chapters(
        &src(&server, "fake"),
        &manga("Берсерк: Тест?"),
        &chapters,
        &storage,
        &library,
        &JobOpts::default(),
        Some(&progress),
        None,
    )
    .await;

    assert_eq!(report.chapters_done, 2, "{:?}", report.errors);
    assert_eq!(report.chapters_locked, 1);
    assert!(!report.cancelled);
    // safe_name в пути тайтла: «Берсерк: Тест?» -> «Берсерк_ Тест_».
    let root = tmp.path().join("Library/Берсерк_ Тест_");
    assert_eq!(report.output_dir, "Library/Берсерк_ Тест_");
    // Канонический JPEG прямо в папке главы; PNG-оригинал на диск не попал.
    assert!(root.join("Том 1 Глава 1/001.jpg").exists());
    let files: Vec<String> = std::fs::read_dir(root.join("Том 1 Глава 1"))
        .unwrap()
        .map(|e| e.unwrap().file_name().into_string().unwrap())
        .collect();
    assert_eq!(files, vec!["001.jpg"], "оригиналы не остаются на диске");
    // CBZ по умолчанию НЕ собирается (ТЗ v2 №4).
    assert!(!root.join("Том 1 Глава 1.cbz").exists());
    // manga.json создан с привязкой источника и обложкой.
    let meta = library.read_meta("Берсерк: Тест?").expect("manga.json");
    assert_eq!(meta.sources["fake"], "id");
    assert_eq!(meta.cover_url, "https://c/cover.jpg");
    {
        let events = events.lock().unwrap();
        assert!(events.iter().any(|(m, ..)| m.contains("готова")));
        assert!(events.iter().any(|(m, ..)| m.contains("платная")));
    }

    // Повторный запуск: всё уже на диске -> skip-existing.
    let report2 = download_chapters(
        &src(&server, "fake"),
        &manga("Берсерк: Тест?"),
        &[chapter("1"), chapter("2")],
        &storage,
        &library,
        &JobOpts::default(),
        None,
        None,
    )
    .await;
    assert_eq!(report2.chapters_skipped, 2);
    assert_eq!(report2.chapters_done, 0);
}

#[tokio::test]
async fn second_source_lands_in_same_folder_and_extends_sources() {
    let server = png_server().await;
    let tmp = tempfile::tempdir().unwrap();
    let storage = FsStorage::new(tmp.path());
    let library = Library::new(tmp.path());

    let r1 = download_chapters(
        &src(&server, "fake"),
        &manga("Тайтл"),
        &[chapter("1")],
        &storage,
        &library,
        &JobOpts::default(),
        None,
        None,
    )
    .await;
    // Докачка новой главы с другого источника — та же папка тайтла.
    let r2 = download_chapters(
        &src(&server, "fake2"),
        &manga("Тайтл"),
        &[chapter("2")],
        &storage,
        &library,
        &JobOpts::default(),
        None,
        None,
    )
    .await;
    assert_eq!(r1.chapters_done + r2.chapters_done, 2);
    assert_eq!(r1.output_dir, r2.output_dir);
    let root = tmp.path().join("Library/Тайтл");
    assert!(root.join("Том 1 Глава 1/001.jpg").exists());
    assert!(root.join("Том 1 Глава 2/001.jpg").exists());
    // sources пополнился обоими сайтами.
    let meta = library.read_meta("Тайтл").expect("manga.json");
    assert_eq!(meta.sources.len(), 2);
    assert_eq!(meta.sources["fake"], "id");
    assert_eq!(meta.sources["fake2"], "id");
    // Источник записан у каждой главы (ключ = "<том>-<номер>").
    assert_eq!(meta.chapter_sources["1-1"], "fake");
    assert_eq!(meta.chapter_sources["1-2"], "fake2");
}

#[tokio::test]
async fn same_volume_number_other_name_is_not_duplicated() {
    // Другой источник зовёт ту же главу иначе («Клейм» vs «Клеймо»):
    // skip-existing сравнивает по (том, номер), дубль-папка не создаётся.
    let server = png_server().await;
    let tmp = tempfile::tempdir().unwrap();
    let storage = FsStorage::new(tmp.path());
    let library = Library::new(tmp.path());

    let named = |name: &str| ChapterInfo {
        name: name.into(),
        ..chapter("2")
    };
    let r1 = download_chapters(
        &src(&server, "fake"),
        &manga("Тайтл"),
        &[named("Клейм")],
        &storage,
        &library,
        &JobOpts::default(),
        None,
        None,
    )
    .await;
    assert_eq!(r1.chapters_done, 1);

    // Тот же (том, номер) с другим названием — пропуск, папка одна.
    let r2 = download_chapters(
        &src(&server, "fake2"),
        &manga("Тайтл"),
        &[named("Клеймо")],
        &storage,
        &library,
        &JobOpts::default(),
        None,
        None,
    )
    .await;
    assert_eq!(r2.chapters_skipped, 1);
    assert_eq!(r2.chapters_done, 0);
    let root = tmp.path().join("Library/Тайтл");
    assert!(root.join("Том 1 Глава 2 — Клейм").exists());
    assert!(!root.join("Том 1 Глава 2 — Клеймо").exists());

    // Форс-перекачка под новым названием: старая папка удаляется, дубля нет.
    let r3 = download_chapters(
        &src(&server, "fake2"),
        &manga("Тайтл"),
        &[named("Клеймо")],
        &storage,
        &library,
        &JobOpts {
            skip_existing: false,
            ..Default::default()
        },
        None,
        None,
    )
    .await;
    assert_eq!(r3.chapters_done, 1);
    assert!(!root.join("Том 1 Глава 2 — Клейм").exists());
    assert!(root.join("Том 1 Глава 2 — Клеймо/001.jpg").exists());
}

#[tokio::test]
async fn cbz_only_when_enabled() {
    let server = png_server().await;
    let tmp = tempfile::tempdir().unwrap();
    let storage = FsStorage::new(tmp.path());
    let library = Library::new(tmp.path());

    let opts = JobOpts {
        make_cbz_files: true,
        ..Default::default()
    };
    let report = download_chapters(
        &src(&server, "fake"),
        &manga("T"),
        &[chapter("1")],
        &storage,
        &library,
        &opts,
        None,
        None,
    )
    .await;
    assert_eq!(report.chapters_done, 1, "{:?}", report.errors);
    let root = tmp.path().join("Library/T");
    assert!(root.join("Том 1 Глава 1.cbz").exists());
}

#[tokio::test]
async fn broken_page_falls_back_to_original() {
    // Данные с PNG-сигнатурой, но не декодируются: канонизация невозможна,
    // страница сохраняется оригиналом (fallback), глава НЕ проваливается.
    let server = MockServer::start().await;
    Mock::given(method("GET"))
        .and(path("/page.png"))
        .respond_with(
            ResponseTemplate::new(200).set_body_bytes(b"\x89PNG\r\n\x1a\n-broken-".to_vec()),
        )
        .mount(&server)
        .await;
    let tmp = tempfile::tempdir().unwrap();
    let storage = FsStorage::new(tmp.path());
    let library = Library::new(tmp.path());

    let report = download_chapters(
        &src(&server, "fake"),
        &manga("T"),
        &[chapter("1")],
        &storage,
        &library,
        &JobOpts::default(),
        None,
        None,
    )
    .await;
    assert_eq!(report.chapters_done, 1, "{:?}", report.errors);
    let dir = tmp.path().join("Library/T/Том 1 Глава 1");
    assert!(dir.join("001.png").exists(), "fallback-оригинал сохранён");
    assert!(!dir.join("001.jpg").exists());
}

#[tokio::test]
async fn force_redownload_clears_stale_pages() {
    let server = png_server().await;
    let tmp = tempfile::tempdir().unwrap();
    let storage = FsStorage::new(tmp.path());
    let library = Library::new(tmp.path());

    download_chapters(
        &src(&server, "fake"),
        &manga("T"),
        &[chapter("1")],
        &storage,
        &library,
        &JobOpts::default(),
        None,
        None,
    )
    .await;
    // «Хвост» от прежней версии главы.
    let dir = tmp.path().join("Library/T/Том 1 Глава 1");
    std::fs::write(dir.join("099.jpg"), b"stale").unwrap();

    let opts = JobOpts {
        skip_existing: false,
        ..Default::default()
    };
    let report = download_chapters(
        &src(&server, "fake"),
        &manga("T"),
        &[chapter("1")],
        &storage,
        &library,
        &opts,
        None,
        None,
    )
    .await;
    assert_eq!(report.chapters_done, 1, "{:?}", report.errors);
    assert!(dir.join("001.jpg").exists());
    assert!(
        !dir.join("099.jpg").exists(),
        "форс-перекачка чистит старые страницы"
    );
}

#[tokio::test]
async fn overwrite_keeps_old_chapter_until_new_one_is_complete() {
    // D65 п.7 «Перекачать с этого источника»: провал перекачки не трогает
    // старую главу; удачная — заменяет её и запоминает новый источник.
    let server = png_server().await;
    let tmp = tempfile::tempdir().unwrap();
    let storage = FsStorage::new(tmp.path());
    let library = Library::new(tmp.path());
    let force = JobOpts {
        skip_existing: false,
        ..Default::default()
    };
    let r1 = download_chapters(
        &src(&server, "senkuro"),
        &manga("T"),
        &[chapter("1")],
        &storage,
        &library,
        &JobOpts::default(),
        None,
        None,
    )
    .await;
    assert_eq!(r1.chapters_done, 1, "{:?}", r1.errors);
    let dir = tmp.path().join("Library/T/Том 1 Глава 1");
    std::fs::write(dir.join("099.jpg"), b"old").unwrap();

    let bad = MockServer::start().await;
    Mock::given(method("GET"))
        .respond_with(ResponseTemplate::new(404))
        .mount(&bad)
        .await;
    let r2 = download_chapters(
        &src(&bad, "mangalib"),
        &manga("T"),
        &[chapter("1")],
        &storage,
        &library,
        &force,
        None,
        None,
    )
    .await;
    assert_eq!(r2.chapters_failed, 1);
    assert!(dir.join("099.jpg").exists(), "старая глава цела");
    assert_eq!(
        library.read_meta("T").unwrap().chapter_sources["1-1"],
        "senkuro"
    );

    let r3 = download_chapters(
        &src(&server, "mangalib"),
        &manga("T"),
        &[chapter("1")],
        &storage,
        &library,
        &force,
        None,
        None,
    )
    .await;
    assert_eq!(r3.chapters_done, 1, "{:?}", r3.errors);
    assert!(dir.join("001.jpg").exists() && !dir.join("099.jpg").exists());
    assert_eq!(
        library.read_meta("T").unwrap().chapter_sources["1-1"],
        "mangalib"
    );
    let left: Vec<_> = std::fs::read_dir(tmp.path().join("Library/T"))
        .unwrap()
        .filter_map(Result::ok)
        .map(|e| e.file_name().to_string_lossy().into_owned())
        .filter(|n| n.contains('~'))
        .collect();
    assert!(left.is_empty(), "временные папки убраны: {left:?}");
}

#[tokio::test]
async fn number_format_drift_is_same_chapter() {
    // Один сайт отдаёт номер «10», другой — «10.0»: это одна глава
    // (канон-ключ), а не дубль-папка и не вечная «новая» в трекере.
    let server = png_server().await;
    let tmp = tempfile::tempdir().unwrap();
    let storage = FsStorage::new(tmp.path());
    let library = Library::new(tmp.path());

    let r1 = download_chapters(
        &src(&server, "fake"),
        &manga("Тайтл"),
        &[chapter("10")],
        &storage,
        &library,
        &JobOpts::default(),
        None,
        None,
    )
    .await;
    assert_eq!(r1.chapters_done, 1, "{:?}", r1.errors);

    let r2 = download_chapters(
        &src(&server, "fake2"),
        &manga("Тайтл"),
        &[chapter("10.0")],
        &storage,
        &library,
        &JobOpts::default(),
        None,
        None,
    )
    .await;
    assert_eq!(r2.chapters_skipped, 1, "{:?}", r2.errors);
    assert_eq!(r2.chapters_done, 0);
    let root = tmp.path().join("Library/Тайтл");
    assert!(root.join("Том 1 Глава 10").exists());
    assert!(!root.join("Том 1 Глава 10.0").exists(), "дубль не создан");
}

#[tokio::test]
async fn interrupted_staging_is_redownloaded_not_skipped() {
    // Крэш посреди скачки оставляет только `~part`-стейджинг: он не считается
    // скачанной главой, повторный запуск качает главу заново и убирает хвост.
    let server = png_server().await;
    let tmp = tempfile::tempdir().unwrap();
    let storage = FsStorage::new(tmp.path());
    let library = Library::new(tmp.path());
    let root = tmp.path().join("Library/T");
    let part = root.join("Том 1 Глава 1~part");
    std::fs::create_dir_all(&part).unwrap();
    std::fs::write(part.join("001.jpg"), b"half").unwrap();

    let report = download_chapters(
        &src(&server, "fake"),
        &manga("T"),
        &[chapter("1")],
        &storage,
        &library,
        &JobOpts::default(),
        None,
        None,
    )
    .await;
    assert_eq!(report.chapters_done, 1, "{:?}", report.errors);
    assert_eq!(report.chapters_skipped, 0, "стейджинг — не скачанная глава");
    assert!(root.join("Том 1 Глава 1/001.jpg").exists());
    assert!(!part.exists(), "хвост стейджинга убран");
}

#[tokio::test]
async fn failed_chapter_leaves_no_dir_and_is_retried() {
    // Сервер отдаёт 404: глава проваливается, финальной папки НЕТ (иначе
    // skip-existing навсегда посчитал бы её готовой), следующий запуск качает.
    let bad = MockServer::start().await;
    Mock::given(method("GET"))
        .and(path("/page.png"))
        .respond_with(ResponseTemplate::new(404))
        .mount(&bad)
        .await;
    let tmp = tempfile::tempdir().unwrap();
    let storage = FsStorage::new(tmp.path());
    let library = Library::new(tmp.path());
    let root = tmp.path().join("Library/T");

    let r1 = download_chapters(
        &src(&bad, "fake"),
        &manga("T"),
        &[chapter("1")],
        &storage,
        &library,
        &JobOpts::default(),
        None,
        None,
    )
    .await;
    assert_eq!(r1.chapters_failed, 1, "{:?}", r1.errors);
    assert!(
        !root.join("Том 1 Глава 1").exists(),
        "провал не публикуется"
    );
    assert!(
        !root.join("Том 1 Глава 1~part").exists(),
        "мусор не копится"
    );

    let good = png_server().await;
    let r2 = download_chapters(
        &src(&good, "fake"),
        &manga("T"),
        &[chapter("1")],
        &storage,
        &library,
        &JobOpts::default(),
        None,
        None,
    )
    .await;
    assert_eq!(r2.chapters_done, 1, "{:?}", r2.errors);
    assert!(root.join("Том 1 Глава 1/001.jpg").exists());
}

#[tokio::test]
async fn cancel_stops_between_chapters() {
    let server = png_server().await;
    let tmp = tempfile::tempdir().unwrap();
    let storage = FsStorage::new(tmp.path());
    let library = Library::new(tmp.path());

    // Отмена срабатывает сразу — ни одна глава не качается.
    let cancel = || true;
    let report = download_chapters(
        &src(&server, "fake"),
        &manga("T"),
        &[chapter("1"), chapter("2")],
        &storage,
        &library,
        &JobOpts::default(),
        None,
        Some(&cancel),
    )
    .await;
    assert!(report.cancelled);
    assert_eq!(report.chapters_done, 0);
    assert!(report.errors.iter().any(|e| e.contains("Отменено")));
    assert_eq!(report.chapters_remaining, 2);
}

#[tokio::test]
async fn pause_mid_chapter_finishes_it_and_reports_remaining() {
    // D44/Q-S2-7: «Пауза» нажата посреди главы 1 — она докачивается целиком,
    // главы 2 и 3 не начинаются и уходят в остаток.
    let server = png_server().await;
    let tmp = tempfile::tempdir().unwrap();
    let storage = FsStorage::new(tmp.path());
    let library = Library::new(tmp.path());
    let pause = std::sync::atomic::AtomicBool::new(false);
    let progress = |msg: &str, _: usize, _: usize, _: usize, _: usize| {
        if msg.starts_with('⬇') {
            pause.store(true, std::sync::atomic::Ordering::SeqCst);
        }
    };
    let paused = || pause.load(std::sync::atomic::Ordering::SeqCst);
    let mut report = download_chapters(
        &src(&server, "fake"),
        &manga("T"),
        &[chapter("1"), chapter("2"), chapter("3")],
        &storage,
        &library,
        &JobOpts::default(),
        Some(&progress),
        Some(&paused),
    )
    .await;
    assert_eq!(report.chapters_done, 1, "{:?}", report.errors);
    assert_eq!(report.chapters_remaining, 2);
    let root = tmp.path().join("Library/T");
    assert!(root.join("Том 1 Глава 1/001.jpg").exists());
    assert!(!root.join("Том 1 Глава 2").exists());

    report.mark_paused();
    assert!(report.paused && !report.cancelled);
    assert!(report.errors.is_empty(), "{:?}", report.errors);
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
