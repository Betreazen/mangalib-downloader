//! Адаптер shikimori.one — порт `mangalib_dl/sources/shikimori.py`.
//! База метаданных без сканов: полезен как эталон «сколько всего глав»,
//! но не для скачивания (can_download=false). Требует осмысленный User-Agent.

use async_trait::async_trait;
use serde_json::Value;

use crate::error::SourceError;
use crate::http;
use crate::source::{ChapterInfo, MangaSource, PageInfo, SearchResult};

use super::{base_client, py_str, str_or_empty};

const API: &str = "https://shikimori.one/api";

pub const ID: &str = "shikimori";
pub const NAME: &str = "Shikimori";
pub const BASE_URL: &str = "https://shikimori.one";
pub const NOTES: &str = "Только метаданные (рейтинг, число глав). Сканы не хостятся.";

/// Shikimori требует User-Agent приложения (порт `_headers`).
const APP_USER_AGENT: &str = "MangaAggregator/1.0";

/// Разбор ответа /api/mangas?search -> SearchResult'ы.
pub fn parse_search(raw: &str, limit: usize) -> Result<Vec<SearchResult>, SourceError> {
    let v: Value =
        serde_json::from_str(raw).map_err(|e| SourceError::Parse(NAME.into(), e.to_string()))?;
    let items = v.as_array().cloned().unwrap_or_default();
    let mut out = Vec::new();
    for m in items.iter().take(limit) {
        let id = m
            .get("id")
            .filter(|v| !v.is_null())
            .map(|v| py_str(Some(v)))
            .ok_or_else(|| SourceError::Parse(NAME.into(), "в манге нет id".into()))?;
        let name = str_or_empty(m.get("name"));
        let title = [str_or_empty(m.get("russian")), name.clone()]
            .into_iter()
            .find(|s| !s.is_empty())
            .unwrap_or_else(|| id.clone());
        let img = m.get("image").cloned().unwrap_or_default();
        out.push(SearchResult {
            source_id: ID.into(),
            manga_id: id,
            title,
            alt_titles: if name.is_empty() { vec![] } else { vec![name] },
            url: format!("{BASE_URL}{}", str_or_empty(m.get("url"))),
            cover: format!("{BASE_URL}{}", str_or_empty(img.get("original"))),
            // `chapters or None`: 0 (онгоинг/неизвестно) -> None.
            chapters_count: m
                .get("chapters")
                .and_then(Value::as_u64)
                .filter(|c| *c > 0)
                .map(|c| c as u32),
            ..Default::default()
        });
    }
    Ok(out)
}

pub struct ShikimoriSource {
    client: reqwest::Client,
    policy: http::RetryPolicy,
}

impl ShikimoriSource {
    pub fn new(token: Option<String>) -> Self {
        Self {
            client: base_client(APP_USER_AGENT, token.as_deref()),
            policy: http::RetryPolicy::default(),
        }
    }
}

#[async_trait]
impl MangaSource for ShikimoriSource {
    fn id(&self) -> &'static str {
        ID
    }
    fn name(&self) -> &'static str {
        NAME
    }
    fn base_url(&self) -> &'static str {
        BASE_URL
    }
    fn can_download(&self) -> bool {
        false
    }

    async fn search(&self, query: &str, limit: usize) -> Result<Vec<SearchResult>, SourceError> {
        let q = vec![
            ("search".to_string(), query.to_string()),
            ("limit".to_string(), limit.to_string()),
        ];
        let resp = http::request_with_retries(
            &self.client,
            reqwest::Method::GET,
            &format!("{API}/mangas"),
            Some(&q),
            None,
            None,
            &self.policy,
        )
        .await?;
        let raw = resp
            .text()
            .await
            .map_err(|e| SourceError::Http(NAME.into(), format!("запрос не удался :: {e}")))?;
        crate::record::tap(&format!("{API}/mangas"), &raw);
        parse_search(&raw, limit)
    }

    /// Число глав известно, но самих глав/страниц нет.
    async fn get_chapters(&self, _manga_id: &str) -> Result<Vec<ChapterInfo>, SourceError> {
        Ok(vec![])
    }

    async fn get_pages(
        &self,
        _manga_id: &str,
        _chapter: &ChapterInfo,
    ) -> Result<Vec<PageInfo>, SourceError> {
        Ok(vec![])
    }
}
