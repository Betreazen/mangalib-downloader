//! Mock-источник для E2E-стенда (`mangadl/tools/e2e`). Включается ТОЛЬКО env
//! `MANGADL_E2E_MOCK=<http://127.0.0.1:PORT>` — тогда реестр состоит из него
//! одного (registry.rs) и приложение не ходит на настоящие сайты.
//! Протокол — DTO ядра как есть, в JSON (сервер: tools/e2e/lib/mock-server.mjs):
//! `GET /search?q=` → `[SearchResult]`, `GET /manga/{id}/chapters` →
//! `[ChapterInfo]`, `GET /manga/{id}/chapter/{chapter_id}/pages` → `[PageInfo]`.
//! Статусы 402/425 отыгрывают «платную» / «ещё не вышла».

use async_trait::async_trait;
use serde::de::DeserializeOwned;

use crate::error::SourceError;
use crate::source::{ChapterInfo, MangaSource, PageInfo, SearchResult};

pub const ID: &str = "mock";
pub const NAME: &str = "Mock (E2E)";
pub const ENV: &str = "MANGADL_E2E_MOCK";

/// Базовый URL mock-сервера из env; `None` = обычный режим.
pub fn base_from_env() -> Option<&'static str> {
    let base = std::env::var(ENV).ok()?;
    let base = base.trim().trim_end_matches('/');
    // ponytail: leak один раз на процесс — реестр статичен и хочет &'static.
    (!base.is_empty()).then(|| &*Box::leak(base.to_string().into_boxed_str()))
}

pub struct MockSource {
    base: &'static str,
    client: reqwest::Client,
}

impl MockSource {
    pub fn new(base: &'static str) -> Self {
        Self {
            base,
            client: crate::http::default_client().expect("reqwest-клиент собирается"),
        }
    }

    /// GET `<base>/<segments…>[?q=]`; сегменты экранируются (id со `/` не ломают путь).
    async fn get<T: DeserializeOwned>(
        &self,
        segments: &[&str],
        q: Option<&str>,
    ) -> Result<T, SourceError> {
        let bad_env = |m: String| SourceError::Http(NAME.into(), format!("{ENV}: {m}"));
        let mut url = reqwest::Url::parse(self.base).map_err(|e| bad_env(e.to_string()))?;
        url.path_segments_mut()
            .map_err(|_| bad_env("не http-URL".into()))?
            .pop_if_empty()
            .extend(segments);
        if let Some(q) = q {
            url.query_pairs_mut().append_pair("q", q);
        }
        let label = url.path().to_string();
        let http = |e: reqwest::Error| SourceError::Http(NAME.into(), e.to_string());
        let resp = self.client.get(url).send().await.map_err(http)?;
        match resp.status().as_u16() {
            402 => return Err(SourceError::Locked(label)),
            425 => return Err(SourceError::Unreleased(label)),
            _ => {}
        }
        resp.error_for_status()
            .map_err(http)?
            .json()
            .await
            .map_err(|e| SourceError::Parse(NAME.into(), e.to_string()))
    }
}

#[async_trait]
impl MangaSource for MockSource {
    fn id(&self) -> &'static str {
        ID
    }
    fn name(&self) -> &'static str {
        NAME
    }
    fn base_url(&self) -> &'static str {
        self.base
    }

    async fn search(&self, query: &str, limit: usize) -> Result<Vec<SearchResult>, SourceError> {
        let mut out: Vec<SearchResult> = self.get(&["search"], Some(query)).await?;
        out.truncate(limit);
        Ok(out)
    }

    async fn get_chapters(&self, manga_id: &str) -> Result<Vec<ChapterInfo>, SourceError> {
        self.get(&["manga", manga_id, "chapters"], None).await
    }

    async fn get_pages(
        &self,
        manga_id: &str,
        chapter: &ChapterInfo,
    ) -> Result<Vec<PageInfo>, SourceError> {
        let segs = ["manga", manga_id, "chapter", &chapter.chapter_id, "pages"];
        self.get(&segs, None).await
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use wiremock::matchers::{method, path, query_param};
    use wiremock::{Mock, MockServer, ResponseTemplate};

    #[tokio::test]
    async fn speaks_dto_json_and_maps_locked() {
        let server = MockServer::start().await;
        Mock::given(method("GET"))
            .and(path("/search"))
            .and(query_param("q", "наруто 1"))
            .respond_with(ResponseTemplate::new(200).set_body_json(serde_json::json!([
                {"source_id": "mock", "manga_id": "a/b", "title": "Т", "alt_titles": [],
                 "url": "", "cover": "", "chapters_count": null, "extra": null}
            ])))
            .mount(&server)
            .await;
        // id со слешем экранируется в один сегмент пути.
        Mock::given(method("GET"))
            .and(path("/manga/a%2Fb/chapter/c3/pages"))
            .respond_with(ResponseTemplate::new(402))
            .mount(&server)
            .await;
        let base: &'static str = Box::leak(server.uri().into_boxed_str());
        let src = MockSource::new(base);

        let found = src.search("наруто 1", 5).await.expect("поиск");
        assert_eq!(found[0].manga_id, "a/b");
        let ch = ChapterInfo {
            chapter_id: "c3".into(),
            ..Default::default()
        };
        let err = src.get_pages("a/b", &ch).await.expect_err("платная");
        assert!(matches!(err, SourceError::Locked(_)), "{err:?}");
    }
}
