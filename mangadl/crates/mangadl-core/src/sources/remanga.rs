//! Адаптер remanga.org (публичный JSON API api.remanga.org/api/v2). Поток:
//! search -> titles/{dir} (ветки по издателю) -> titles/chapters?branch_id
//! (страницами, пока есть `next`) -> titles/chapters/{id}.
//! v2 (с 2026-11): список — в `results`, объекты тайтла/главы — без обёртки
//! `content`, `count` молча режется до 50, `avg_rating` бывает строкой.
//! Чистые `parse_*` принимают сырой текст ответа — тестируются на фикстурах.

use async_trait::async_trait;
use serde_json::Value;

use crate::config;
use crate::error::SourceError;
use crate::http;
use crate::source::{CatalogEntry, ChapterInfo, MangaSource, PageInfo, SearchResult};

use super::{base_client, py_str, str_or_empty};

const API: &str = "https://api.remanga.org/api/v2";
const IMG_CDN: &str = "https://remanga.org";

pub const ID: &str = "remanga";
pub const NAME: &str = "ReManga";
pub const BASE_URL: &str = "https://remanga.org";

/// Размер страницы списка глав (больше 50 API v2 не отдаёт).
pub const CHAPTERS_PAGE_SIZE: usize = 50;
/// Страховка от бесконечной пагинации, если сервер зациклит `next`
/// (см. webtoons::MAX_LIST_PAGES). 600×50 = 30к глав на ветку — с запасом.
const MAX_CHAPTER_PAGES: u32 = 600;

/// Размер страницы каталога.
pub const CATALOG_PAGE_SIZE: usize = 30;

fn parse_json(raw: &str) -> Result<Value, SourceError> {
    serde_json::from_str(raw).map_err(|e| SourceError::Parse(NAME.into(), e.to_string()))
}

/// Элементы списочного ответа v2 (`results`). Нет ключа — схема снова
/// поменялась: ошибка, а не тихие «0 тайтлов» (так прошла миграция на v2).
fn results(v: &Value) -> Result<&[Value], SourceError> {
    v.get("results")
        .and_then(Value::as_array)
        .map(Vec::as_slice)
        .ok_or_else(|| SourceError::Parse(NAME.into(), "в ответе нет `results`".into()))
}

/// Метка 18+ (D14, Q-S2-3): эротика или яой. Нет обоих полей — `None`.
fn remanga_adult(it: &Value) -> Option<bool> {
    let erotic = it.get("is_erotic").and_then(Value::as_bool);
    let yaoi = it.get("is_yaoi").and_then(Value::as_bool);
    erotic.or(yaoi)?;
    Some(erotic == Some(true) || yaoi == Some(true))
}

/// Есть ли следующая страница: v2 кладёт в `next` номер или URL, в конце — null.
fn has_next(v: &Value) -> bool {
    !matches!(v.get("next"), None | Some(Value::Null))
}

/// Разбор ответа /search/ -> SearchResult'ы.
pub fn parse_search(raw: &str, limit: usize) -> Result<Vec<SearchResult>, SourceError> {
    let v = parse_json(raw)?;
    let mut out = Vec::new();
    for it in results(&v)?.iter().take(limit) {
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
            adult: remanga_adult(it),
            ..Default::default()
        });
    }
    Ok(out)
}

/// Разбор страницы каталога search/catalog/?ordering=-score (их взвешенный
/// топ; `-rating` в v2 — сырое среднее, наверху малоголосые «десятки»)
/// -> (записи для сводного топа, есть ли следующая страница).
/// avg_rating — шкала 10 (число или строка), total_votes.
pub fn parse_catalog(raw: &str) -> Result<(Vec<CatalogEntry>, bool), SourceError> {
    let v = parse_json(raw)?;
    let mut out = Vec::new();
    for it in results(&v)? {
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
            rating: it
                .get("avg_rating")
                .and_then(|r| r.as_f64().or_else(|| r.as_str()?.parse().ok()))
                .unwrap_or(0.0) as f32,
            rating_scale: 10.0,
            votes: it.get("total_votes").and_then(Value::as_u64).unwrap_or(0) as u32,
            adult: None, // в каталоге is_erotic нет
        });
    }
    Ok((out, has_next(&v)))
}

/// Ветки тайтла из titles/{dir}: (branch_id, команда через запятую).
pub fn parse_branches(raw: &str) -> Result<Vec<(i64, String)>, SourceError> {
    let v = parse_json(raw)?;
    let mut out = Vec::new();
    for br in v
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

/// Одна страница списка глав ветки (titles/chapters?branch_id&page)
/// -> (главы, есть ли следующая страница).
pub fn parse_chapters_page(
    raw: &str,
    team: &str,
    branch_id: i64,
) -> Result<(Vec<ChapterInfo>, bool), SourceError> {
    let v = parse_json(raw)?;
    let chapters = results(&v)?
        .iter()
        .filter_map(Value::as_object)
        .map(|ch| ChapterInfo {
            chapter_id: py_str(ch.get("id")),
            volume: py_str(ch.get("tome")),
            number: py_str(ch.get("chapter")),
            name: str_or_empty(ch.get("name")).trim().to_string(),
            team: team.into(),
            branch_id: Some(branch_id.to_string()),
            // Платная, если не куплена этим аккаунтом (купленная качается).
            paid: ch.get("is_paid").and_then(Value::as_bool) == Some(true)
                && ch.get("is_bought").and_then(Value::as_bool) != Some(true),
        })
        .collect();
    Ok((chapters, has_next(&v)))
}

/// Страницы главы; pages бывает плоским списком или списком списков
/// (развороты) — разворачиваем. Нумерация с 1, страницы без link
/// пропускаются, но индекс продолжает расти (как enumerate в Python).
pub fn parse_pages(raw: &str) -> Result<Vec<PageInfo>, SourceError> {
    let content = parse_json(raw)?;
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
                headers: super::referer_headers(BASE_URL),
                ..Default::default()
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
                let (chunk, more) = parse_chapters_page(&raw, &team, bid)?;
                // Пустая страница при живом `next` — защита от зацикленного API.
                let done = !more || chunk.is_empty();
                out.extend(chunk);
                if done {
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
                ("ordering".to_string(), "-score".to_string()),
                ("count".to_string(), CATALOG_PAGE_SIZE.to_string()),
                ("page".to_string(), page.to_string()),
            ];
            let raw = self.get_text(&format!("{API}/search/catalog/"), &q).await?;
            let (chunk, more) = parse_catalog(&raw)?;
            let done = !more || chunk.is_empty();
            out.extend(chunk);
            if done {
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
    fn paid_unless_bought() {
        let raw = r#"{"results":[
            {"id":1,"tome":1,"chapter":"5","is_paid":true,"is_bought":false},
            {"id":2,"tome":1,"chapter":"6","is_paid":true,"is_bought":true},
            {"id":3,"tome":1,"chapter":"7"}],"next":null}"#;
        let (ch, _) = parse_chapters_page(raw, "T", 1).expect("разобрано");
        assert_eq!(
            ch.iter().map(|c| c.paid).collect::<Vec<_>>(),
            [true, false, false]
        );
    }

    #[test]
    fn adult_from_erotic_or_yaoi_flags() {
        let r = |s: &str| {
            parse_search(&format!(r#"{{"results":[{{"dir":"x",{s}}}]}}"#), 1).expect("разобран")[0]
                .adult
        };
        assert_eq!(r(r#""is_erotic":true,"is_yaoi":false"#), Some(true));
        assert_eq!(r(r#""is_erotic":false,"is_yaoi":true"#), Some(true));
        assert_eq!(r(r#""is_erotic":false,"is_yaoi":false"#), Some(false));
        assert_eq!(
            r(r#""main_name":"T""#),
            None,
            "нет полей — метка неизвестна"
        );
    }

    #[test]
    fn pages_flatten_spreads() {
        // Порт test_remanga_pages_flattens_spreads: список списков + dict.
        let raw = r#"{"pages":[
            [{"link":"a.jpg"},{"link":"b.jpg"}],
            {"link":"c.jpg"},
            "мусор"
        ]}"#;
        let pages = parse_pages(raw).expect("разобрано");
        let urls: Vec<&str> = pages.iter().map(|p| p.url.as_str()).collect();
        assert_eq!(urls, vec!["a.jpg", "b.jpg", "c.jpg"]);
        assert_eq!(pages[0].headers["Referer"], "https://remanga.org/");
    }

    #[test]
    fn page_without_link_keeps_numbering() {
        let raw = r#"{"pages":[{"link":"a.jpg"},{"nope":1},{"link":"c.jpg"}]}"#;
        let pages = parse_pages(raw).expect("разобрано");
        assert_eq!(pages.len(), 2);
        assert_eq!((pages[0].index, pages[1].index), (1, 3));
    }

    #[test]
    fn paid_unbought_chapter_is_locked() {
        // Ранний доступ: страниц нет, is_paid=true, не куплена.
        let raw = r#"{"pages":[],"is_paid":true,"is_bought":false,"is_published":true}"#;
        assert!(matches!(parse_pages(raw), Err(SourceError::Locked(_))));
    }

    #[test]
    fn paid_but_bought_returns_pages_not_locked() {
        let raw = r#"{"pages":[{"link":"a.jpg"}],"is_paid":true,"is_bought":true}"#;
        assert_eq!(parse_pages(raw).expect("куплена").len(), 1);
    }

    #[test]
    fn unpublished_chapter_is_unreleased() {
        let raw = r#"{"pages":[],"is_paid":false,"is_published":false}"#;
        assert!(matches!(parse_pages(raw), Err(SourceError::Unreleased(_))));
    }

    #[test]
    fn last_page_has_no_next_and_string_rating_parses() {
        // v2: последняя страница — next=null; avg_rating приходит строкой.
        let raw = r#"{"next":null,"results":[{"dir":"x","main_name":"X","avg_rating":"8.1","total_votes":5}]}"#;
        let (entries, more) = parse_catalog(raw).expect("разобрано");
        assert!(!more);
        assert!((entries[0].rating - 8.1).abs() < 1e-4);
        let (chapters, more) =
            parse_chapters_page(r#"{"next":null,"results":[]}"#, "", 1).expect("разобрано");
        assert!(chapters.is_empty() && !more);
    }

    #[test]
    fn missing_results_is_parse_error_not_empty_list() {
        // Старая схема v1 (`content`) — так выглядит следующий дрейф API.
        let raw = r#"{"content":[{"dir":"x"}]}"#;
        assert!(matches!(parse_search(raw, 5), Err(SourceError::Parse(..))));
    }
}
