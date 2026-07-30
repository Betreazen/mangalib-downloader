//! Адаптер remanga.org — порт `mangalib_dl/sources/remanga.py` (публичный JSON
//! API api.remanga.org). Поток: search -> titles/{dir} (ветки по издателю) ->
//! titles/chapters?branch_id (страницами по 100) -> titles/chapters/{id}.
//! Чистые `parse_*` принимают сырой текст ответа — тестируются на фикстурах.

use std::collections::HashMap;

use async_trait::async_trait;
use serde_json::Value;

use crate::config;
use crate::error::SourceError;
use crate::http;
use crate::source::{CatalogEntry, ChapterInfo, MangaSource, PageInfo, SearchResult};

use super::{base_client, py_str, str_or_empty};

const API: &str = "https://api.remanga.org/api";
const IMG_CDN: &str = "https://remanga.org";

pub const ID: &str = "remanga";
pub const NAME: &str = "ReManga";
pub const BASE_URL: &str = "https://remanga.org";

/// Размер страницы списка глав (count=100 в Python).
pub const CHAPTERS_PAGE_SIZE: usize = 100;
/// Страховка от бесконечной пагинации, если сервер игнорирует `page`
/// (см. webtoons::MAX_LIST_PAGES). 300×100 = 30к глав на ветку — с запасом.
const MAX_CHAPTER_PAGES: u32 = 300;

/// Размер страницы каталога (count>30 API отклоняет).
pub const CATALOG_PAGE_SIZE: usize = 30;

fn parse_json(raw: &str) -> Result<Value, SourceError> {
    serde_json::from_str(raw).map_err(|e| SourceError::Parse(NAME.into(), e.to_string()))
}

/// Разбор ответа /search/ -> SearchResult'ы.
pub fn parse_search(raw: &str, limit: usize) -> Result<Vec<SearchResult>, SourceError> {
    let v = parse_json(raw)?;
    let items = v
        .get("content")
        .and_then(Value::as_array)
        .cloned()
        .unwrap_or_default();
    let mut out = Vec::new();
    for it in items.iter().take(limit) {
        // Обложка: dict с high/mid/low, путь относительный к сайту.
        let cover = match it.get("cover") {
            Some(Value::Object(c)) => {
                let path = [c.get("high"), c.get("mid"), c.get("low")]
                    .into_iter()
                    .flatten()
                    .filter_map(Value::as_str)
                    .find(|s| !s.is_empty())
                    .unwrap_or_default();
                format!("{IMG_CDN}{path}")
            }
            _ => String::new(),
        };
        let dir = str_or_empty(it.get("dir"));
        let secondary = str_or_empty(it.get("secondary_name"));
        let title = [str_or_empty(it.get("main_name")), secondary.clone()]
            .into_iter()
            .find(|s| !s.is_empty())
            .unwrap_or_else(|| dir.clone());
        out.push(SearchResult {
            source_id: ID.into(),
            manga_id: dir.clone(),
            title,
            alt_titles: if secondary.is_empty() {
                vec![]
            } else {
                vec![secondary]
            },
            url: format!("{BASE_URL}/manga/{dir}"),
            cover,
            chapters_count: it
                .get("count_chapters")
                .and_then(Value::as_u64)
                .map(|c| c as u32),
            ..Default::default()
        });
    }
    Ok(out)
}

/// Разбор страницы каталога search/catalog/?ordering=-rating (их взвешенный
/// топ) -> записи для сводного топа. avg_rating — шкала 10, total_votes.
pub fn parse_catalog(raw: &str) -> Result<Vec<CatalogEntry>, SourceError> {
    let v = parse_json(raw)?;
    let items = v
        .get("content")
        .and_then(Value::as_array)
        .cloned()
        .unwrap_or_default();
    let mut out = Vec::new();
    for it in &items {
        let dir = str_or_empty(it.get("dir"));
        if dir.is_empty() {
            continue;
        }
        let secondary = str_or_empty(it.get("secondary_name"));
        let title = [
            str_or_empty(it.get("main_name")),
            str_or_empty(it.get("rus_name")),
            secondary.clone(),
        ]
        .into_iter()
        .find(|s| !s.is_empty())
        .unwrap_or_else(|| dir.clone());
        let alt_titles: Vec<String> = [secondary, str_or_empty(it.get("en_name"))]
            .into_iter()
            .filter(|s| !s.is_empty() && *s != title)
            .collect();
        let cover = match it.get("cover") {
            // Топу хватает превью среднего размера.
            Some(Value::Object(c)) => [c.get("mid"), c.get("high"), c.get("low")]
                .into_iter()
                .flatten()
                .filter_map(Value::as_str)
                .find(|s| !s.is_empty())
                .map(|p| format!("{IMG_CDN}{p}"))
                .unwrap_or_default(),
            _ => String::new(),
        };
        out.push(CatalogEntry {
            source_id: ID.into(),
            manga_id: dir.clone(),
            title,
            alt_titles,
            cover,
            url: format!("{BASE_URL}/manga/{dir}"),
            rating: it.get("avg_rating").and_then(Value::as_f64).unwrap_or(0.0) as f32,
            rating_scale: 10.0,
            votes: it.get("total_votes").and_then(Value::as_u64).unwrap_or(0) as u32,
        });
    }
    Ok(out)
}

/// Ветки тайтла из titles/{dir}: (branch_id, команда через запятую).
pub fn parse_branches(raw: &str) -> Result<Vec<(i64, String)>, SourceError> {
    let v = parse_json(raw)?;
    let content = v.get("content").cloned().unwrap_or_default();
    let mut out = Vec::new();
    for br in content
        .get("branches")
        .and_then(Value::as_array)
        .into_iter()
        .flatten()
    {
        let Some(bid) = br.get("id").and_then(Value::as_i64) else {
            continue;
        };
        let team = br
            .get("publishers")
            .and_then(Value::as_array)
            .into_iter()
            .flatten()
            .filter_map(|p| p.get("name").and_then(Value::as_str))
            .filter(|n| !n.is_empty())
            .collect::<Vec<_>>()
            .join(", ");
        out.push((bid, team));
    }
    Ok(out)
}

/// Одна страница списка глав ветки (titles/chapters?branch_id&page).
pub fn parse_chapters_page(
    raw: &str,
    team: &str,
    branch_id: i64,
) -> Result<Vec<ChapterInfo>, SourceError> {
    let v = parse_json(raw)?;
    let items = v
        .get("content")
        .and_then(Value::as_array)
        .cloned()
        .unwrap_or_default();
    Ok(items
        .iter()
        .filter_map(Value::as_object)
        .map(|ch| ChapterInfo {
            chapter_id: py_str(ch.get("id")),
            volume: py_str(ch.get("tome")),
            number: py_str(ch.get("chapter")),
            name: str_or_empty(ch.get("name")).trim().to_string(),
            team: team.into(),
            branch_id: Some(branch_id.to_string()),
        })
        .collect())
}

/// Страницы главы; pages бывает плоским списком или списком списков
/// (развороты) — разворачиваем. Нумерация с 1, страницы без link
/// пропускаются, но индекс продолжает расти (как enumerate в Python).
pub fn parse_pages(raw: &str) -> Result<Vec<PageInfo>, SourceError> {
    let v = parse_json(raw)?;
    let content = v.get("content").cloned().unwrap_or_default();
    let raw_pages = content
        .get("pages")
        .and_then(Value::as_array)
        .cloned()
        .unwrap_or_default();
    let mut flat: Vec<&Value> = Vec::new();
    for item in &raw_pages {
        match item {
            Value::Array(a) => flat.extend(a.iter()),
            Value::Object(_) => flat.push(item),
            _ => {}
        }
    }
    let pages: Vec<PageInfo> = flat
        .iter()
        .enumerate()
        .filter_map(|(i, p)| {
            let link = p
                .get("link")
                .and_then(Value::as_str)
                .filter(|s| !s.is_empty())?;
            Some(PageInfo {
                index: (i + 1) as u32,
                url: link.into(),
                headers: HashMap::from([("Referer".to_string(), format!("{BASE_URL}/"))]),
            })
        })
        .collect();
    if !pages.is_empty() {
        return Ok(pages);
    }
    // Пусто — выясняем причину (паритет с MangaLib): платная (ранний доступ) /
    // ещё не опубликована, чтобы пайплайн посчитал chapters_locked/unreleased,
    // а не «скачано 0 страниц».
    let flag = |k: &str| content.get(k).and_then(Value::as_bool);
    if flag("is_paid") == Some(true) && flag("is_bought") != Some(true) {
        return Err(SourceError::Locked(NAME.into()));
    }
    if flag("is_published") == Some(false) {
        return Err(SourceError::Unreleased(NAME.into()));
    }
    Ok(pages)
}

pub struct ReMangaSource {
    client: reqwest::Client,
    policy: http::RetryPolicy,
}

impl ReMangaSource {
    pub fn new(token: Option<String>) -> Self {
        Self {
            client: base_client(config::USER_AGENT, token.as_deref()),
            policy: http::RetryPolicy::default(),
        }
    }

    async fn get_text(&self, url: &str, query: &[(String, String)]) -> Result<String, SourceError> {
        let resp = http::request_with_retries(
            &self.client,
            reqwest::Method::GET,
            url,
            Some(query),
            None,
            None, // без лимитера — как base.py::_get_json
            &self.policy,
        )
        .await?;
        let text = resp.text().await.map_err(|e| {
            SourceError::Http(NAME.into(), format!("запрос не удался: {url} :: {e}"))
        })?;
        crate::record::tap(url, &text);
        Ok(text)
    }
}

#[async_trait]
impl MangaSource for ReMangaSource {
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
        let q = vec![
            ("query".to_string(), query.to_string()),
            ("count".to_string(), limit.to_string()),
        ];
        let raw = self.get_text(&format!("{API}/search/"), &q).await?;
        parse_search(&raw, limit)
    }

    async fn get_chapters(&self, manga_id: &str) -> Result<Vec<ChapterInfo>, SourceError> {
        let raw = self
            .get_text(&format!("{API}/titles/{manga_id}/"), &[])
            .await?;
        let mut out = Vec::new();
        for (bid, team) in parse_branches(&raw)? {
            let mut page: u32 = 1;
            while page <= MAX_CHAPTER_PAGES {
                let q = vec![
                    ("branch_id".to_string(), bid.to_string()),
                    ("count".to_string(), CHAPTERS_PAGE_SIZE.to_string()),
                    ("page".to_string(), page.to_string()),
                ];
                let raw = self
                    .get_text(&format!("{API}/titles/chapters/"), &q)
                    .await?;
                let chunk = parse_chapters_page(&raw, &team, bid)?;
                let n = chunk.len();
                out.extend(chunk);
                if n < CHAPTERS_PAGE_SIZE {
                    break;
                }
                page += 1;
            }
            if page > MAX_CHAPTER_PAGES {
                tracing::warn!(branch = %bid, "пагинация глав упёрлась в потолок — список может быть неполным");
            }
        }
        Ok(out)
    }

    async fn get_pages(
        &self,
        _manga_id: &str,
        chapter: &ChapterInfo,
    ) -> Result<Vec<PageInfo>, SourceError> {
        let raw = self
            .get_text(
                &format!("{API}/titles/chapters/{}/", chapter.chapter_id),
                &[],
            )
            .await?;
        parse_pages(&raw)
    }

    async fn catalog_top(&self, limit: usize) -> Result<Vec<CatalogEntry>, SourceError> {
        let mut out = Vec::new();
        let mut page: u32 = 1;
        while out.len() < limit {
            let q = vec![
                ("ordering".to_string(), "-rating".to_string()),
                ("count".to_string(), CATALOG_PAGE_SIZE.to_string()),
                ("page".to_string(), page.to_string()),
            ];
            let raw = self.get_text(&format!("{API}/search/catalog/"), &q).await?;
            let chunk = parse_catalog(&raw)?;
            let n = chunk.len();
            out.extend(chunk);
            if n < CATALOG_PAGE_SIZE {
                break;
            }
            page += 1;
        }
        out.truncate(limit);
        Ok(out)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn pages_flatten_spreads() {
        // Порт test_remanga_pages_flattens_spreads: список списков + dict.
        let raw = r#"{"content":{"pages":[
            [{"link":"a.jpg"},{"link":"b.jpg"}],
            {"link":"c.jpg"},
            "мусор"
        ]}}"#;
        let pages = parse_pages(raw).expect("разобрано");
        let urls: Vec<&str> = pages.iter().map(|p| p.url.as_str()).collect();
        assert_eq!(urls, vec!["a.jpg", "b.jpg", "c.jpg"]);
        assert_eq!(pages[0].headers["Referer"], "https://remanga.org/");
    }

    #[test]
    fn page_without_link_keeps_numbering() {
        let raw = r#"{"content":{"pages":[{"link":"a.jpg"},{"nope":1},{"link":"c.jpg"}]}}"#;
        let pages = parse_pages(raw).expect("разобрано");
        assert_eq!(pages.len(), 2);
        assert_eq!((pages[0].index, pages[1].index), (1, 3));
    }

    #[test]
    fn paid_unbought_chapter_is_locked() {
        // Ранний доступ: страниц нет, is_paid=true, не куплена.
        let raw =
            r#"{"content":{"pages":[],"is_paid":true,"is_bought":false,"is_published":true}}"#;
        assert!(matches!(parse_pages(raw), Err(SourceError::Locked(_))));
    }

    #[test]
    fn paid_but_bought_returns_pages_not_locked() {
        let raw = r#"{"content":{"pages":[{"link":"a.jpg"}],"is_paid":true,"is_bought":true}}"#;
        assert_eq!(parse_pages(raw).expect("куплена").len(), 1);
    }

    #[test]
    fn unpublished_chapter_is_unreleased() {
        let raw = r#"{"content":{"pages":[],"is_paid":false,"is_published":false}}"#;
        assert!(matches!(parse_pages(raw), Err(SourceError::Unreleased(_))));
    }
}
