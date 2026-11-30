//! Охрана «один тайтл — одна скачка»: параллельный вызов на тот же тайтл не
//! должен чистить чужой `~part`-стейджинг и публиковать неполную главу.

use async_trait::async_trait;
use mangadl_core::error::SourceError;
use mangadl_core::library::Library;
use mangadl_core::service::{download_chapters, JobOpts, MangaRef};
use mangadl_core::source::{ChapterInfo, MangaSource, PageInfo, SearchResult};
use mangadl_core::storage::FsStorage;
use std::time::Duration;
use wiremock::matchers::{method, path};
use wiremock::{Mock, MockServer, ResponseTemplate};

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
        unreachable!()
    }
    async fn get_chapters(&self, _m: &str) -> Result<Vec<ChapterInfo>, SourceError> {
        unreachable!()
    }
    async fn get_pages(&self, _m: &str, _c: &ChapterInfo) -> Result<Vec<PageInfo>, SourceError> {
        Ok(vec![PageInfo {
            index: 1,
            url: self.page_url.clone(),
            headers: Default::default(),
            ..Default::default()
        }])
    }
}

#[tokio::test]
async fn concurrent_download_of_same_title_is_rejected_as_busy() {
    let mut png = std::io::Cursor::new(Vec::new());
    image::DynamicImage::new_rgb8(4, 4)
        .write_to(&mut png, image::ImageFormat::Png)
        .unwrap();
    let server = MockServer::start().await;
    Mock::given(method("GET"))
        .and(path("/page.png"))
        .respond_with(
            ResponseTemplate::new(200)
                .set_body_bytes(png.into_inner())
                .set_delay(Duration::from_millis(800)),
        )
        .mount(&server)
        .await;
    let tmp = tempfile::tempdir().unwrap();
    let storage = FsStorage::new(tmp.path());
    let library = Library::new(tmp.path());
    let src = FakeSource {
        page_url: format!("{}/page.png", server.uri()),
    };
    let manga = MangaRef {
        title: "Тайтл",
        manga_id: "id",
        cover_url: "",
        adult: None,
    };
    let ch = [ChapterInfo {
        chapter_id: "1".into(),
        volume: "1".into(),
        number: "1".into(),
        ..Default::default()
    }];
    let opts = JobOpts::default();
    let run = || download_chapters(&src, &manga, &ch, &storage, &library, &opts, None, None);

    let (a, b) = tokio::join!(run(), async {
        tokio::time::sleep(Duration::from_millis(300)).await;
        run().await
    });

    assert!(b.busy, "второй вызов должен получить busy: {b:?}");
    assert_eq!(b.chapters_done, 0);
    assert!(!a.busy);
    assert_eq!(a.chapters_done, 1, "{:?}", a.errors);
    let root = tmp.path().join("Library/Тайтл");
    assert!(root.join("Том 1 Глава 1/001.jpg").exists());
    assert!(!root.join("Том 1 Глава 1~part").exists());

    // Флаг снят: повторный вызов проходит (skip-existing).
    let c = run().await;
    assert!(!c.busy);
    assert_eq!(c.chapters_skipped, 1);
}
