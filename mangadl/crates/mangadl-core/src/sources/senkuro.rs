//! Адаптер senkuro.com — порт `mangalib_dl/sources/senkuro.py` (GraphQL,
//! Tachiyomi-совместимый срез). Ветки перевода этот срез не отдаёт.
//! Чистые `parse_*` принимают сырой текст ответа — тестируются на фикстурах.

use std::time::Duration;

use async_trait::async_trait;
use serde_json::{json, Value};

use crate::config;
use crate::error::SourceError;
use crate::source::{CatalogEntry, ChapterInfo, MangaSource, PageInfo, SearchResult};

const GQL: &str = "https://api.senkuro.com/graphql";

const SEARCH_Q: &str =
    "query($q:String!){mangaTachiyomiSearch(query:$q){mangas{id slug titles{lang content}}}}";
const CHAPTERS_Q: &str =
    "query($m:ID!){mangaTachiyomiChapters(mangaId:$m){chapters{id name number volume}}}";
const PAGES_Q: &str =
    "query($m:ID!,$c:ID!){mangaTachiyomiChapterPages(mangaId:$m,chapterId:$c){pages{url}}}";
// Каталог по рейтингу (главная схема, не Tachiyomi-срез); интроспекция у API
// закрыта, поля подобраны по ошибкам-подсказкам. Голосов схема не отдаёт.
const CATALOG_Q: &str = "query($n:Int!,$c:String){mangas(first:$n,after:$c,orderBy:{field:SCORE,direction:DESC}){pageInfo{hasNextPage endCursor}edges{node{id slug score titles{lang content}cover{original{url}}}}}}";

/// Размер страницы каталога (first в CATALOG_Q).
pub const CATALOG_PAGE_SIZE: usize = 50;

pub const ID: &str = "senkuro";
pub const NAME: &str = "Senkuro";
pub const BASE_URL: &str = "https://senkuro.com";

use super::py_str_or_empty;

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
        // Грязная запись без id пропускается, а не роняет всю выдачу.
        let Some(manga_id) = m.get("id").and_then(Value::as_str) else {
            tracing::debug!("senkuro: манга без id пропущена");
            continue;
        };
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
    let mut out = Vec::new();
    for c in &chapters {
        // Битая глава пропускается, а не сносит весь список: иначе агрегатор
        // посчитает «0 глав» и сайт проиграет выбор best.
        let Some(id) = c.get("id").and_then(Value::as_str) else {
            tracing::debug!("senkuro: глава без id пропущена");
            continue;
        };
        out.push(ChapterInfo {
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
        });
    }
    Ok(out)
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

/// Разбор страницы каталога mangas(orderBy:SCORE) -> (записи, курсор
/// следующей страницы). score — шкала 10; голосов API не отдаёт (votes=0,
/// оценка показывается в топе, но не взвешивается).
pub fn parse_catalog(raw: &str) -> Result<(Vec<CatalogEntry>, Option<String>), SourceError> {
    let data = gql_data(raw)?;
    let conn = &data["mangas"];
    let edges = conn["edges"].as_array().cloned().unwrap_or_default();
    let mut out = Vec::new();
    for e in &edges {
        let node = &e["node"];
        let Some(id) = node.get("id").and_then(Value::as_str) else {
            continue;
        };
        let slug = node.get("slug").and_then(Value::as_str).unwrap_or_default();
        let titles = node
            .get("titles")
            .and_then(Value::as_array)
            .cloned()
            .unwrap_or_default();
        let (title, alts) = pick_title(&titles);
        out.push(CatalogEntry {
            source_id: ID.into(),
            manga_id: id.into(),
            title: if title.is_empty() { slug.into() } else { title },
            alt_titles: alts,
            cover: node["cover"]["original"]["url"]
                .as_str()
                .unwrap_or_default()
                .to_string(),
            url: format!("{BASE_URL}/manga/{slug}"),
            rating: node.get("score").and_then(Value::as_f64).unwrap_or(0.0) as f32,
            rating_scale: 10.0,
            votes: 0,
            adult: None, // senkuro метку в каталоге не отдаёт
        });
    }
    let next = (conn["pageInfo"]["hasNextPage"].as_bool() == Some(true))
        .then(|| conn["pageInfo"]["endCursor"].as_str().map(str::to_string))
        .flatten();
    Ok((out, next))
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
        let client = crate::http::client_builder()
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
        let text = resp.text().await.map_err(|e| {
            SourceError::Http(NAME.into(), format!("GraphQL запрос не удался :: {e}"))
        })?;
        crate::record::tap(GQL, &text);
        Ok(text)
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

    async fn catalog_top(&self, limit: usize) -> Result<Vec<CatalogEntry>, SourceError> {
        let mut out = Vec::new();
        let mut cursor: Option<String> = None;
        while out.len() < limit {
            let raw = self
                .gql(CATALOG_Q, json!({ "n": CATALOG_PAGE_SIZE, "c": cursor }))
                .await?;
            let (chunk, next) = parse_catalog(&raw)?;
            if chunk.is_empty() {
                break;
            }
            out.extend(chunk);
            match next {
                Some(c) => cursor = Some(c),
                None => break,
            }
        }
        out.truncate(limit);
        Ok(out)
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

    #[test]
    fn chapters_skip_record_without_id_keep_rest() {
        // Одна грязная запись не сносит весь список (иначе агрегатор
        // видел бы «0 глав» и сайт проигрывал выбор best).
        let raw = r#"{"data":{"mangaTachiyomiChapters":{"chapters":[
            {"number":"1"},
            {"id":"ok","volume":"1","number":"2","name":"x"}
        ]}}}"#;
        let out = parse_chapters(raw).expect("список разбирается");
        assert_eq!(out.len(), 1);
        assert_eq!(out[0].chapter_id, "ok");
    }
}
