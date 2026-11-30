//! Адаптер mangapoisk.me — детали источника в docs/SITES.md.
//! Laravel + Inertia.js: страница поиска — обычный HTML; страницы тайтла/главы
//! несут JSON Inertia в атрибуте `data-page` (`scraper::attr` уже HTML-декодирует).
//! Поток: search /search?q= -> chapters /manga/{slug}?tab=chapters&page=N
//! (пагинация по meta.last_page) -> pages /manga/{slug}/chapter/{vol}-{num}.

use async_trait::async_trait;
use scraper::{Html, Selector};
use serde_json::Value;

use crate::config;
use crate::error::SourceError;
use crate::http;
use crate::source::{ChapterInfo, MangaSource, PageInfo, SearchResult, SourceStatus};

use super::{base_client_accept, py_str_or_empty, referer_headers, str_or_empty, HTML_ACCEPT};

pub const ID: &str = "mangapoisk";
pub const NAME: &str = "MangaPoisk";
// Канонический хост (реестровый .live 301-редиректит сюда). Домен исторически
// мигрирует (.ru/.io/.net/.live/.me) — держим одной константой.
pub const BASE_URL: &str = "https://mangapoisk.me";
pub const NOTES: &str = "Laravel+Inertia; JSON в data-page. Пагинация глав per_page=50.";
/// Страховка от бесконечной пагинации при кривом `last_page` с сервера
/// (см. webtoons::MAX_LIST_PAGES). 300×50 = 15к глав — с запасом.
const MAX_CHAPTER_PAGES: u64 = 300;

fn selector(css: &str) -> Selector {
    Selector::parse(css).expect("валидный CSS-селектор")
}

/// JSON Inertia из атрибута `data-page` (scraper отдаёт уже декодированное значение).
pub fn decode_data_page(html: &str) -> Result<Value, SourceError> {
    let doc = Html::parse_document(html);
    let raw = doc
        .select(&selector("[data-page]"))
        .next()
        .and_then(|el| el.value().attr("data-page"))
        .ok_or_else(|| SourceError::Parse(NAME.into(), "нет атрибута data-page".into()))?;
    serde_json::from_str(raw).map_err(|e| SourceError::Parse(NAME.into(), e.to_string()))
}

/// Карточки поиска (Blade HTML): `a[href^="/manga/"]` -> SearchResult.
pub fn parse_search(html: &str, limit: usize) -> Vec<SearchResult> {
    let doc = Html::parse_document(html);
    let mut seen = std::collections::HashSet::new();
    let mut out = Vec::new();
    for a in doc.select(&selector(r#"a[href^="/manga/"]"#)) {
        let Some(href) = a.value().attr("href") else {
            continue;
        };
        let slug = href["/manga/".len()..]
            .split(['/', '?', '#'])
            .next()
            .unwrap_or("");
        if slug.is_empty() || !seen.insert(slug.to_string()) {
            continue;
        }
        let title = a
            .value()
            .attr("title")
            .map(str::trim)
            .filter(|s| !s.is_empty())
            .map(str::to_string)
            .unwrap_or_else(|| {
                let t = a.text().collect::<String>().trim().to_string();
                if t.is_empty() {
                    slug.to_string()
                } else {
                    t
                }
            });
        out.push(SearchResult {
            source_id: ID.into(),
            manga_id: slug.into(),
            title,
            url: format!("{BASE_URL}/manga/{slug}"),
            ..Default::default()
        });
        if out.len() >= limit {
            break;
        }
    }
    out
}

/// `props.chapters.data[]` -> главы, и meta.last_page (1, если meta нет).
pub fn parse_chapters_page(page: &Value) -> (Vec<ChapterInfo>, u64) {
    let chapters = page.pointer("/props/chapters");
    let data = chapters
        .and_then(|c| c.get("data"))
        .and_then(Value::as_array)
        .cloned()
        .unwrap_or_default();
    let out = data
        .iter()
        .filter_map(Value::as_object)
        .map(|ch| {
            let volume = py_str_or_empty(ch.get("volume"));
            let number = py_str_or_empty(ch.get("number"));
            // chapter_id = сегмент после /chapter/ (или собранный vol-num).
            let chapter_id = str_or_empty(ch.get("link"))
                .split("/chapter/")
                .nth(1)
                .map(|s| s.split(['?', '#']).next().unwrap_or(s).to_string())
                .filter(|s| !s.is_empty())
                .unwrap_or_else(|| format!("{volume}-{number}"));
            ChapterInfo {
                chapter_id,
                volume,
                number,
                name: str_or_empty(ch.get("name")).trim().to_string(),
                ..Default::default()
            }
        })
        .collect();
    let last_page = chapters
        .and_then(|c| c.pointer("/meta/last_page"))
        .and_then(Value::as_u64)
        .unwrap_or(1);
    (out, last_page)
}

/// `props.chapter.data.pages[]` -> PageInfo (index=number, абсолютный link, Referer).
pub fn parse_pages(page: &Value) -> Vec<PageInfo> {
    page.pointer("/props/chapter/data/pages")
        .and_then(Value::as_array)
        .map(|arr| {
            arr.iter()
                .enumerate()
                .filter_map(|(i, p)| {
                    let url = str_or_empty(p.get("link"));
                    if url.is_empty() {
                        return None;
                    }
                    let index = p
                        .get("number")
                        .and_then(Value::as_u64)
                        .map(|n| n as u32)
                        .unwrap_or(i as u32 + 1);
                    Some(PageInfo {
                        index,
                        url,
                        headers: referer_headers(BASE_URL),
                        ..Default::default()
                    })
                })
                .collect()
        })
        .unwrap_or_default()
}

pub struct MangaPoiskSource {
    client: reqwest::Client,
    policy: http::RetryPolicy,
}

impl MangaPoiskSource {
    pub fn new(token: Option<String>) -> Self {
        Self {
            // Inertia-сайт ветвится по Accept: с application/json отдаёт пустой
            // JSON вместо HTML-каталога — берём браузерный Accept (HTML_ACCEPT).
            client: base_client_accept(config::USER_AGENT, token.as_deref(), HTML_ACCEPT),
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
            None,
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
impl MangaSource for MangaPoiskSource {
    fn id(&self) -> &'static str {
        ID
    }
    fn name(&self) -> &'static str {
        NAME
    }
    fn base_url(&self) -> &'static str {
        BASE_URL
    }
    fn status(&self) -> SourceStatus {
        SourceStatus::Unverified
    }

    async fn search(&self, query: &str, limit: usize) -> Result<Vec<SearchResult>, SourceError> {
        let q = vec![("q".to_string(), query.to_string())];
        let raw = self.get_text(&format!("{BASE_URL}/search"), &q).await?;
        Ok(parse_search(&raw, limit))
    }

    async fn get_chapters(&self, manga_id: &str) -> Result<Vec<ChapterInfo>, SourceError> {
        let url = format!("{BASE_URL}/manga/{manga_id}");
        let mut out = Vec::new();
        let mut page: u64 = 1;
        loop {
            let q = vec![
                ("tab".to_string(), "chapters".to_string()),
                ("page".to_string(), page.to_string()),
            ];
            let raw = self.get_text(&url, &q).await?;
            let (chunk, last_page) = parse_chapters_page(&decode_data_page(&raw)?);
            out.extend(chunk);
            if page >= last_page {
                break;
            }
            // last_page приходит с сервера — не даём кривому значению
            // (или зацикленной отдаче) гонять нас бесконечно (см. webtoons).
            if page >= MAX_CHAPTER_PAGES {
                tracing::warn!(
                    manga_id,
                    "пагинация глав упёрлась в потолок — список может быть неполным"
                );
                break;
            }
            page += 1;
        }
        Ok(out)
    }

    async fn get_pages(
        &self,
        manga_id: &str,
        chapter: &ChapterInfo,
    ) -> Result<Vec<PageInfo>, SourceError> {
        let raw = self
            .get_text(
                &format!("{BASE_URL}/manga/{manga_id}/chapter/{}", chapter.chapter_id),
                &[],
            )
            .await?;
        Ok(parse_pages(&decode_data_page(&raw)?))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn search_extracts_slug_and_title_dedup() {
        let html = r#"
            <a href="/manga/berserk-of-gluttony" title="Ненасытный Берсерк" class="px-1"><img></a>
            <a href="/manga/berserk-of-gluttony" title="дубль"><img></a>
            <a href="/genres/action">жанр</a>
        "#;
        let out = parse_search(html, 10);
        assert_eq!(out.len(), 1);
        assert_eq!(out[0].manga_id, "berserk-of-gluttony");
        assert_eq!(out[0].title, "Ненасытный Берсерк");
        assert_eq!(
            out[0].url,
            "https://mangapoisk.me/manga/berserk-of-gluttony"
        );
    }

    #[test]
    fn decode_and_parse_chapters_with_entities_and_meta() {
        // data-page экранирован HTML-сущностями (как отдаёт Inertia).
        let html = r#"<div id="app" data-page="{&quot;component&quot;:&quot;Manga/Show&quot;,&quot;props&quot;:{&quot;chapters&quot;:{&quot;data&quot;:[{&quot;link&quot;:&quot;/manga/x/chapter/2-119&quot;,&quot;name&quot;:&quot;Риск&quot;,&quot;volume&quot;:&quot;2&quot;,&quot;number&quot;:&quot;119&quot;},{&quot;link&quot;:&quot;/manga/x/chapter/0-699.5&quot;,&quot;name&quot;:&quot;&quot;,&quot;volume&quot;:&quot;&quot;,&quot;number&quot;:&quot;699.5&quot;}],&quot;meta&quot;:{&quot;current_page&quot;:1,&quot;last_page&quot;:5}}}}"></div>"#;
        let page = decode_data_page(html).expect("data-page разобран");
        let (ch, last) = parse_chapters_page(&page);
        assert_eq!(last, 5);
        assert_eq!(ch.len(), 2);
        assert_eq!(ch[0].chapter_id, "2-119");
        assert_eq!((ch[0].volume.as_str(), ch[0].number.as_str()), ("2", "119"));
        assert_eq!(ch[0].name, "Риск");
        // дробный номер + пустой том сохраняются.
        assert_eq!(ch[1].chapter_id, "0-699.5");
        assert_eq!(ch[1].volume, "");
        assert_eq!(ch[1].number, "699.5");
    }

    #[test]
    fn removed_title_yields_no_chapters() {
        // Снятый правообладателем тайтл: data пуст, meta нет -> [], last_page=1.
        let page: Value = serde_json::json!({"props":{"chapters":{"data":[]}}});
        let (ch, last) = parse_chapters_page(&page);
        assert!(ch.is_empty());
        assert_eq!(last, 1);
    }

    #[test]
    fn pages_map_number_url_and_referer() {
        // Реальная форма: props.chapter.data.pages[] (не props.pages).
        let page: Value = serde_json::json!({"props":{"chapter":{"data":{"pages":[
            {"link":"https://static2.mangapoisk.me/pages/a.jpg","number":1},
            {"link":"https://static2.mangapoisk.me/pages/b.jpg","number":2},
            {"link":"","number":3}
        ]}}}});
        let pages = parse_pages(&page);
        assert_eq!(pages.len(), 2);
        assert_eq!(pages[0].index, 1);
        assert_eq!(pages[1].url, "https://static2.mangapoisk.me/pages/b.jpg");
        assert_eq!(pages[0].headers["Referer"], "https://mangapoisk.me/");
    }
}
