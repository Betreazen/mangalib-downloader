//! Адаптер senkuro.com — порт `mangalib_dl/sources/senkuro.py` (GraphQL,
//! Tachiyomi-совместимый срез). Ветки перевода этот срез не отдаёт.
//! Чистые `parse_*` принимают сырой текст ответа — тестируются на фикстурах.

use std::time::Duration;

use async_trait::async_trait;
use serde_json::{json, Value};

use crate::config;
use crate::error::SourceError;
use crate::source::{ChapterInfo, MangaSource, PageInfo, SearchResult};

const GQL: &str = "https://api.senkuro.com/graphql";

const SEARCH_Q: &str =
    "query($q:String!){mangaTachiyomiSearch(query:$q){mangas{id slug titles{lang content}}}}";
const CHAPTERS_Q: &str =
    "query($m:ID!){mangaTachiyomiChapters(mangaId:$m){chapters{id name number volume}}}";
const PAGES_Q: &str =
    "query($m:ID!,$c:ID!){mangaTachiyomiChapterPages(mangaId:$m,chapterId:$c){pages{url}}}";

pub const ID: &str = "senkuro";
pub const NAME: &str = "Senkuro";
pub const BASE_URL: &str = "https://senkuro.com";

/// str(x or "") из Python: null/0/"" -> "", число -> его строка.
fn py_str_or_empty(v: Option<&Value>) -> String {
    match v {
        None | Some(Value::Null) => String::new(),
        Some(Value::String(s)) => s.clone(),
        Some(Value::Number(n)) if n.as_f64() == Some(0.0) => String::new(),
        Some(other) => other.to_string(),
    }
}

/// Разбор GraphQL-конверта: ошибки -> SourceError, иначе поле data.
fn gql_data(raw: &str) -> Result<Value, SourceError> {
    let v: Value = serde_json::from_str(raw)
        .map_err(|e| SourceError::Parse(NAME.into(), format!("GraphQL запрос не удался :: {e}")))?;
    if let Some(errs) = v.get("errors").and_then(Value::as_array) {
        if let Some(first) = errs.first() {
            let msg = first
                .get("message")
                .and_then(Value::as_str)
                .unwrap_or("GraphQL error");
            return Err(SourceError::Parse(NAME.into(), msg.into()));
        }
    }
    Ok(v.get("data").cloned().unwrap_or_else(|| json!({})))
}

/// Порт `_pick_title`: RU -> EN -> первый попавшийся; остальное — в alt.
pub fn pick_title(titles: &[Value]) -> (String, Vec<String>) {
    // Vec вместо HashMap — сохраняем порядок вставки, как dict в Python.
    let mut by_lang: Vec<(String, String)> = Vec::new();
    for t in titles {
        let Some(content) = t
            .get("content")
            .and_then(Value::as_str)
            .filter(|c| !c.is_empty())
        else {
            continue;
        };
        let lang = t
            .get("lang")
            .and_then(Value::as_str)
            .unwrap_or_default()
            .to_string();
        match by_lang.iter_mut().find(|(l, _)| *l == lang) {
            Some(entry) => entry.1 = content.to_string(),
            None => by_lang.push((lang, content.to_string())),
        }
    }
    let get = |lang: &str| {
        by_lang
            .iter()
            .find(|(l, _)| l == lang)
            .map(|(_, v)| v.clone())
    };
    let main = get("RU")
        .or_else(|| get("EN"))
        .or_else(|| by_lang.first().map(|(_, v)| v.clone()))
        .unwrap_or_default();
    let alts = by_lang
        .iter()
        .map(|(_, v)| v.clone())
        .filter(|v| !v.is_empty() && *v != main)
        .collect();
    (main, alts)
}

/// Разбор ответа mangaTachiyomiSearch (полный GraphQL-конверт).
pub fn parse_search(raw: &str, limit: usize) -> Result<Vec<SearchResult>, SourceError> {
    let data = gql_data(raw)?;
    let mangas = data["mangaTachiyomiSearch"]["mangas"]
        .as_array()
        .cloned()
        .unwrap_or_default();
    let mut out = Vec::new();
    for m in mangas.iter().take(limit) {
        let titles = m
            .get("titles")
            .and_then(Value::as_array)
            .cloned()
            .unwrap_or_default();
        let (title, alts) = pick_title(&titles);
        let slug = m.get("slug").and_then(Value::as_str).unwrap_or_default();
        let manga_id = m
            .get("id")
            .and_then(Value::as_str)
            .ok_or_else(|| SourceError::Parse(NAME.into(), "в манге нет id".into()))?;
        out.push(SearchResult {
            source_id: ID.into(),
            manga_id: manga_id.into(),
            title: if title.is_empty() { slug.into() } else { title },
            alt_titles: alts,
            url: format!("{BASE_URL}/manga/{slug}"),
            ..Default::default()
        });
    }
    Ok(out)
}

/// Разбор ответа mangaTachiyomiChapters.
pub fn parse_chapters(raw: &str) -> Result<Vec<ChapterInfo>, SourceError> {
    let data = gql_data(raw)?;
    let chapters = data["mangaTachiyomiChapters"]["chapters"]
        .as_array()
        .cloned()
        .unwrap_or_default();
    chapters
        .iter()
        .map(|c| {
            let id = c
                .get("id")
                .and_then(Value::as_str)
                .ok_or_else(|| SourceError::Parse(NAME.into(), "в главе нет id".into()))?;
            Ok(ChapterInfo {
                chapter_id: id.into(),
                volume: py_str_or_empty(c.get("volume")),
                number: py_str_or_empty(c.get("number")),
                name: c
                    .get("name")
                    .and_then(Value::as_str)
                    .unwrap_or_default()
                    .trim()
                    .to_string(),
                ..Default::default()
            })
        })
        .collect()
}

/// Разбор ответа mangaTachiyomiChapterPages. Нумерация с 1; страницы без url
/// пропускаются, но индекс продолжает расти (как enumerate в Python).
pub fn parse_pages(raw: &str) -> Result<Vec<PageInfo>, SourceError> {
    let data = gql_data(raw)?;
    let pages = data["mangaTachiyomiChapterPages"]["pages"]
        .as_array()
        .cloned()
        .unwrap_or_default();
    Ok(pages
        .iter()
        .enumerate()
        .filter_map(|(i, p)| {
            let url = p
                .get("url")
                .and_then(Value::as_str)
                .filter(|u| !u.is_empty())?;
            Some(PageInfo {
                index: (i + 1) as u32,
                url: url.into(),
                ..Default::default()
            })
        })
        .collect())
}

pub struct SenkuroSource {
    client: reqwest::Client,
}

impl SenkuroSource {
    pub fn new(token: Option<String>) -> Self {
        // Порт base.py::_headers — UA/Accept (+ Authorization при токене).
        let mut headers = reqwest::header::HeaderMap::new();
        headers.insert(
            reqwest::header::ACCEPT,
            reqwest::header::HeaderValue::from_static("application/json, text/plain, */*"),
        );
        if let Some(t) = token {
            let t = t.trim().to_string();
            let value = if t.to_lowercase().starts_with("bearer ") {
                t
            } else {
                format!("Bearer {t}")
            };
            // Токен с недопустимыми для заголовка символами просто не шлём.
            if let Ok(v) = reqwest::header::HeaderValue::from_str(&value) {
                headers.insert(reqwest::header::AUTHORIZATION, v);
            }
        }
        let client = reqwest::Client::builder()
            .user_agent(config::USER_AGENT)
            .timeout(Duration::from_secs_f64(config::REQUEST_TIMEOUT_SECS))
            .default_headers(headers)
            .build()
            .expect("reqwest-клиент собирается");
        Self { client }
    }

    async fn gql(&self, query: &str, variables: Value) -> Result<String, SourceError> {
        let resp = self
            .client
            .post(GQL)
            .json(&json!({ "query": query, "variables": variables }))
            .send()
            .await
            .map_err(|e| {
                SourceError::Http(NAME.into(), format!("GraphQL запрос не удался :: {e}"))
            })?;
        if !resp.status().is_success() {
            return Err(SourceError::Http(
                NAME.into(),
                format!(
                    "GraphQL запрос не удался :: HTTP {}",
                    resp.status().as_u16()
                ),
            ));
        }
        resp.text()
            .await
            .map_err(|e| SourceError::Http(NAME.into(), format!("GraphQL запрос не удался :: {e}")))
    }
}

#[async_trait]
impl MangaSource for SenkuroSource {
    fn id(&self) -> &'static str {
        ID
    }
    fn name(&self) -> &'static str {
        NAME
    }
    fn base_url(&self) -> &'static str {
        BASE_URL
    }

    async fn search(&self, query: &str, limit: usize) -> Result<Vec<SearchResult>, SourceError> {
        let raw = self.gql(SEARCH_Q, json!({ "q": query })).await?;
        parse_search(&raw, limit)
    }

    async fn get_chapters(&self, manga_id: &str) -> Result<Vec<ChapterInfo>, SourceError> {
        let raw = self.gql(CHAPTERS_Q, json!({ "m": manga_id })).await?;
        parse_chapters(&raw)
    }

    async fn get_pages(
        &self,
        manga_id: &str,
        chapter: &ChapterInfo,
    ) -> Result<Vec<PageInfo>, SourceError> {
        let raw = self
            .gql(PAGES_Q, json!({ "m": manga_id, "c": chapter.chapter_id }))
            .await?;
        parse_pages(&raw)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn pick_title_prefers_ru() {
        // Порт test_senkuro_pick_title_prefers_ru.
        let titles = vec![
            json!({"lang": "EN", "content": "Naruto"}),
            json!({"lang": "RU", "content": "Наруто"}),
            json!({"lang": "JA", "content": "NARUTO"}),
        ];
        let (main, alts) = pick_title(&titles);
        assert_eq!(main, "Наруто");
        assert!(alts.contains(&"Naruto".to_string()) && alts.contains(&"NARUTO".to_string()));
    }

    #[test]
    fn gql_errors_become_source_error() {
        let raw = r#"{"errors":[{"message":"boom"}]}"#;
        let err = parse_search(raw, 5).expect_err("ошибка GraphQL");
        assert!(err.to_string().contains("boom"));
    }
}
