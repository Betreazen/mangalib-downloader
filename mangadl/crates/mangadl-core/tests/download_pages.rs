//! Скачка страниц через OutputStorage — канонические JPEG в папке главы,
//! fallback-оригинал для недекодируемого, заголовки (Referer), прогресс, CBZ.

use std::collections::HashMap;
use std::sync::Mutex;

use mangadl_core::download::{download_chapter_pages, DownloadOpts};
use mangadl_core::http::{rate_limiter, RetryPolicy};
use mangadl_core::source::PageInfo;
use mangadl_core::storage::{FsStorage, OutputStorage};
use wiremock::matchers::{header, method, path};
use wiremock::{Mock, MockServer, ResponseTemplate};

const PNG_BYTES: &[u8] = b"\x89PNG\r\n\x1a\n-fake-png-body";
const JPG_BYTES: &[u8] = b"\xff\xd8\xff\xe0-fake-jpg-body";

fn opts() -> DownloadOpts {
    DownloadOpts {
        concurrency: 2,
        rate_rps: 100.0,
        retry: RetryPolicy {
            max_retries: 2,
            backoff: 0.01,
            max_retry_after: 1.0,
        },
    }
}

#[tokio::test]
async fn downloads_pages_with_headers_and_packs_cbz() {
    let server = MockServer::start().await;
    // Страница 1 отдаётся только с проброшенным Referer (как CDN источников).
    Mock::given(method("GET"))
        .and(path("/p1"))
        .and(header("Referer", "https://example.site/"))
        .respond_with(ResponseTemplate::new(200).set_body_bytes(PNG_BYTES))
        .expect(1)
        .mount(&server)
        .await;
    Mock::given(method("GET"))
        .and(path("/p2"))
        .respond_with(ResponseTemplate::new(200).set_body_bytes(JPG_BYTES))
        .expect(1)
        .mount(&server)
        .await;

    let pages = vec![
        PageInfo {
            index: 1,
            url: format!("{}/p1", server.uri()),
            headers: HashMap::from([("Referer".to_string(), "https://example.site/".to_string())]),
            ..Default::default()
        },
        PageInfo {
            index: 2,
            url: format!("{}/p2", server.uri()),
            headers: HashMap::new(),
            ..Default::default()
        },
    ];

    let tmp = tempfile::tempdir().unwrap();
    let storage = FsStorage::new(tmp.path());
    let progress_log = Mutex::new(Vec::new());
    let progress = |done: usize, total: usize, _msg: &str| {
        progress_log.lock().unwrap().push((done, total));
    };

    let saved = download_chapter_pages(
        &reqwest::Client::new(),
        &pages,
        &storage,
        "Глава 1",
        &opts(),
        &rate_limiter(opts().rate_rps),
        Some(&progress),
    )
    .await
    .expect("скачка успешна");

    assert_eq!(saved, 2);
    // «PNG» с битым телом не декодируется -> fallback-оригинал 001.png;
    // исходный JPEG канонический уже сам по себе -> 002.jpg как есть.
    assert!(tmp.path().join("Глава 1/001.png").exists());
    assert!(tmp.path().join("Глава 1/002.jpg").exists());
    assert!(storage.exists("Глава 1"));

    {
        let log = progress_log.lock().unwrap();
        assert_eq!(log.len(), 2);
        assert_eq!(log.last(), Some(&(2, 2)));
    }

    // CBZ из скачанного.
    storage
        .make_cbz("Глава 1", "Глава 1.cbz")
        .await
        .expect("CBZ собран");
    let cbz = std::fs::File::open(tmp.path().join("Глава 1.cbz")).unwrap();
    let mut archive = zip::ZipArchive::new(cbz).unwrap();
    let names: Vec<String> = (0..archive.len())
        .map(|i| archive.by_index(i).unwrap().name().unwrap().into_owned())
        .collect();
    assert_eq!(names, vec!["001.png", "002.jpg"]);
}

#[tokio::test]
async fn failed_page_is_skipped_rest_saved() {
    // Одна битая страница (404, как неполная CDN-нода mangadex) НЕ должна ронять
    // всю главу: пропускаем её, сохраняем остальные (партиал лучше нуля).
    let server = MockServer::start().await;
    Mock::given(method("GET"))
        .and(path("/ok"))
        .respond_with(ResponseTemplate::new(200).set_body_bytes(JPG_BYTES))
        .mount(&server)
        .await;
    Mock::given(method("GET"))
        .and(path("/broken"))
        .respond_with(ResponseTemplate::new(404))
        .mount(&server)
        .await;

    let pages = vec![
        PageInfo {
            index: 1,
            url: format!("{}/ok", server.uri()),
            headers: HashMap::new(),
            ..Default::default()
        },
        PageInfo {
            index: 2,
            url: format!("{}/broken", server.uri()),
            headers: HashMap::new(),
            ..Default::default()
        },
    ];

    let tmp = tempfile::tempdir().unwrap();
    let storage = FsStorage::new(tmp.path());
    let saved = download_chapter_pages(
        &reqwest::Client::new(),
        &pages,
        &storage,
        "ch",
        &opts(),
        &rate_limiter(opts().rate_rps),
        None,
    )
    .await
    .expect("частичная скачка не должна падать");
    assert_eq!(saved, 1, "сохранена только рабочая страница");
    let names: Vec<String> = std::fs::read_dir(tmp.path().join("ch"))
        .unwrap()
        .map(|e| e.unwrap().file_name().into_string().unwrap())
        .collect();
    assert_eq!(names, vec!["001.jpg"], "битая 002 пропущена");
}

#[tokio::test]
async fn empty_page_list_errors() {
    // Пустой список страниц -> Err, не тихий Ok(0): на этом инварианте
    // держится предохранитель «0 страниц = failed» в service.rs.
    let tmp = tempfile::tempdir().unwrap();
    let storage = FsStorage::new(tmp.path());
    let err = download_chapter_pages(
        &reqwest::Client::new(),
        &[],
        &storage,
        "ch",
        &opts(),
        &rate_limiter(5.0),
        None,
    )
    .await
    .expect_err("0 страниц -> ошибка");
    assert!(err.to_string().contains("ни одной страницы"), "{err}");
}

#[tokio::test]
async fn all_pages_failed_errors() {
    // Если не скачалось НИЧЕГО (в т.ч. comx-архив оборвался) — глава провалена.
    let server = MockServer::start().await;
    Mock::given(method("GET"))
        .and(path("/broken"))
        .respond_with(ResponseTemplate::new(404))
        .mount(&server)
        .await;
    let pages = vec![PageInfo {
        index: 1,
        url: format!("{}/broken", server.uri()),
        headers: HashMap::new(),
        ..Default::default()
    }];
    let tmp = tempfile::tempdir().unwrap();
    let storage = FsStorage::new(tmp.path());
    let err = download_chapter_pages(
        &reqwest::Client::new(),
        &pages,
        &storage,
        "ch",
        &opts(),
        &rate_limiter(opts().rate_rps),
        None,
    )
    .await
    .expect_err("0 страниц -> ошибка");
    assert!(err.to_string().contains("HTTP 404"), "{err}");
}

#[tokio::test]
async fn node_404_falls_back_to_uploads() {
    // D65: узел MD@Home отдаёт 404 на всю главу — страница берётся с запасного
    // адреса (uploads.mangadex.org), тот же /data/<hash>/<file>.
    let server = MockServer::start().await;
    Mock::given(method("GET"))
        .and(path("/node/data/h/1.jpg"))
        .respond_with(ResponseTemplate::new(404))
        .mount(&server)
        .await;
    Mock::given(method("GET"))
        .and(path("/uploads/data/h/1.jpg"))
        .respond_with(ResponseTemplate::new(200).set_body_bytes(JPG_BYTES))
        .expect(1)
        .mount(&server)
        .await;

    let pages = vec![PageInfo {
        index: 1,
        url: format!("{}/node/data/h/1.jpg", server.uri()),
        fallback: Some(format!("{}/uploads/data/h/1.jpg", server.uri())),
        ..Default::default()
    }];
    let tmp = tempfile::tempdir().unwrap();
    let storage = FsStorage::new(tmp.path());
    let saved = download_chapter_pages(
        &reqwest::Client::new(),
        &pages,
        &storage,
        "ch",
        &opts(),
        &rate_limiter(opts().rate_rps),
        None,
    )
    .await
    .expect("запасной адрес спасает главу");
    assert_eq!(saved, 1);
    assert!(tmp.path().join("ch").join("001.jpg").exists());
}
