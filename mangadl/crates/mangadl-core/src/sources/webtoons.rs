//! Адаптер webtoons.com — детали источника в docs/SITES.md.
//! HTML-скрап (публичного JSON API нет), локаль жёстко `en` (ru нет). Поток:
//! search /en/search?keyword= (карточки `/list?title_no=`) ->
//! chapters /en/<genre>/<slug>/list?title_no=&page=N (пагинация до «нет новых
//! эпизодов») -> pages viewer (картинки `img._images[data-url]`).
//! Картинки на `webtoon-phinf.pstatic.net` требуют `Referer` на домен webtoons
//! (иначе CDN отдаёт 403).

use std::collections::HashMap;
use std::collections::HashSet;

use async_trait::async_trait;
use scraper::{Html, Selector};

use crate::config;
use crate::error::SourceError;
use crate::http;
use crate::source::{ChapterInfo, MangaSource, PageInfo, SearchResult, SourceStatus};

use super::base_client;

pub const ID: &str = "webtoons";
pub const NAME: &str = "WEBTOON";
pub const BASE_URL: &str = "https://www.webtoons.com";
pub const NOTES: &str = "HTML-скрап, локаль en; картинки требуют Referer webtoons.";

/// CDN 403 без точного Referer — значение без слэша.
const REFERER: &str = "https://www.webtoons.com";
/// Страховка от бесконечного цикла пагинации (длинные тайтлы — сотни эпизодов).
/// ponytail: 300 страниц по ~10 эпизодов = ~3000 эпизодов; поднять, если упрётся.
const MAX_LIST_PAGES: u32 = 300;

fn selector(css: &str) -> Selector {
    Selector::parse(css).expect("валидный CSS-селектор")
}

/// Значение query-параметра из href (`?a=1&episode_no=8` -> "8").
fn query_param<'a>(href: &'a str, key: &str) -> Option<&'a str> {
    let start = href.find(&format!("{key}="))? + key.len() + 1;
    let rest = &href[start..];
    let end = rest.find(['&', '#']).unwrap_or(rest.len());
    (end > 0).then(|| &rest[..end])
}

/// Относительный путь без ведущего `/` (абсолютный href -> обрезаем схему+хост).
fn rel_path(href: &str) -> &str {
    match href.find("/en/") {
        Some(i) => &href[i + 1..],
        None => href.trim_start_matches('/'),
    }
}

fn referer_header() -> HashMap<String, String> {
    HashMap::from([("Referer".to_string(), REFERER.to_string())])
}

/// Карточки поиска: ссылки `/…/list?title_no=` -> SearchResult.
/// manga_id = "<genre>/<slug>/<title_no>" (самодостаточно для get_chapters).
pub fn parse_search(html: &str, limit: usize) -> Vec<SearchResult> {
    let doc = Html::parse_document(html);
    let subj = selector(".subj");
    let img = selector("img");
    let mut seen: HashSet<String> = HashSet::new();
    let mut out = Vec::new();
    for a in doc.select(&selector(r#"a[href*="/list?title_no="]"#)) {
        let Some(href) = a.value().attr("href") else {
            continue;
        };
        let Some(title_no) = query_param(href, "title_no") else {
            continue;
        };
        // путь после /en/: "<genre>/<slug>/list"
        let path = rel_path(href);
        let path = path.strip_prefix("en/").unwrap_or(path);
        let mut segs = path.split(['/', '?']);
        let (Some(genre), Some(slug)) = (segs.next(), segs.next()) else {
            continue;
        };
        if genre.is_empty() || slug.is_empty() || !seen.insert(title_no.to_string()) {
            continue;
        }
        let title = a
            .select(&subj)
            .next()
            .map(|n| n.text().collect::<String>().trim().to_string())
            .filter(|s| !s.is_empty())
            .or_else(|| {
                a.select(&img)
                    .next()
                    .and_then(|i| i.value().attr("alt"))
                    .map(str::to_string)
            })
            .filter(|s| !s.is_empty())
            .unwrap_or_else(|| slug.to_string());
        let cover = a
            .select(&img)
            .filter_map(|i| i.value().attr("src").or_else(|| i.value().attr("data-url")))
            .find(|s| s.starts_with("http"))
            .unwrap_or_default()
            .to_string();
        out.push(SearchResult {
            source_id: ID.into(),
            manga_id: format!("{genre}/{slug}/{title_no}"),
            title,
            url: format!("{BASE_URL}/en/{genre}/{slug}/list?title_no={title_no}"),
            cover,
            ..Default::default()
        });
        if out.len() >= limit {
            break;
        }
    }
    out
}

/// Одна страница списка эпизодов: `a[href*="/viewer?"]` -> ChapterInfo.
/// chapter_id = относительный путь вьюера; number = episode_no. Без сортировки —
/// её делает get_chapters после склейки страниц.
pub fn parse_chapters(html: &str) -> Vec<ChapterInfo> {
    let doc = Html::parse_document(html);
    let subj = selector(".subj");
    let mut out = Vec::new();
    for a in doc.select(&selector(r#"a[href*="/viewer?"]"#)) {
        let Some(href) = a.value().attr("href") else {
            continue;
        };
        let Some(ep) = query_param(href, "episode_no") else {
            continue;
        };
        let name = a
            .select(&subj)
            .next()
            .map(|n| n.text().collect::<String>().trim().to_string())
            .unwrap_or_default();
        out.push(ChapterInfo {
            chapter_id: rel_path(href).to_string(),
            number: ep.to_string(),
            name,
            ..Default::default()
        });
    }
    out
}

/// Вьюер: `img._images` с реальным URL в `data-url` (не placeholder `src`).
pub fn parse_pages(html: &str) -> Vec<PageInfo> {
    let doc = Html::parse_document(html);
    let mut out = Vec::new();
    for img in doc.select(&selector("img._images")) {
        let Some(url) = img.value().attr("data-url") else {
            continue;
        };
        let lower = url.to_lowercase();
        if lower.contains("bg_transparency")
            || ![".jpg", ".jpeg", ".png", ".webp"]
                .iter()
                .any(|ext| lower.contains(ext))
        {
            continue;
        }
        out.push(PageInfo {
            index: out.len() as u32 + 1,
            url: url.to_string(),
            headers: referer_header(),
            ..Default::default()
        });
    }
    out
}

pub struct WebtoonsSource {
    client: reqwest::Client,
    policy: http::RetryPolicy,
}

impl WebtoonsSource {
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
impl MangaSource for WebtoonsSource {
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
        let q = vec![("keyword".to_string(), query.to_string())];
        let raw = self.get_text(&format!("{BASE_URL}/en/search"), &q).await?;
        Ok(parse_search(&raw, limit))
    }

    async fn get_chapters(&self, manga_id: &str) -> Result<Vec<ChapterInfo>, SourceError> {
        // manga_id = "<genre>/<slug>/<title_no>".
        let mut it = manga_id.splitn(3, '/');
        let genre = it.next().unwrap_or("");
        let slug = it.next().unwrap_or("");
        let title_no = it.next().unwrap_or("");
        let url = format!("{BASE_URL}/en/{genre}/{slug}/list");
        let mut all = Vec::new();
        let mut seen: HashSet<String> = HashSet::new();
        for page in 1..=MAX_LIST_PAGES {
            let q = vec![
                ("title_no".to_string(), title_no.to_string()),
                ("page".to_string(), page.to_string()),
            ];
            let raw = self.get_text(&url, &q).await?;
            let mut added = 0;
            for ch in parse_chapters(&raw) {
                if seen.insert(ch.number.clone()) {
                    all.push(ch);
                    added += 1;
                }
            }
            if added == 0 {
                break;
            }
        }
        // Свежие сверху -> возрастание по episode_no.
        all.sort_by(|a, b| {
            let (x, y) = (
                a.number.parse::<f64>().unwrap_or(0.0),
                b.number.parse::<f64>().unwrap_or(0.0),
            );
            x.partial_cmp(&y).unwrap_or(std::cmp::Ordering::Equal)
        });
        Ok(all)
    }

    async fn get_pages(
        &self,
        _manga_id: &str,
        chapter: &ChapterInfo,
    ) -> Result<Vec<PageInfo>, SourceError> {
        // chapter_id уже несёт полный путь вьюера с title_no/episode_no.
        let raw = self
            .get_text(&format!("{BASE_URL}/{}", chapter.chapter_id), &[])
            .await?;
        Ok(parse_pages(&raw))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn search_reads_originals_and_canvas_dedup_by_title_no() {
        let html = r#"
            <a href="/en/romance/truebeauty/list?title_no=1436"><p class="subj">True Beauty</p><img src="https://webtoon-phinf.pstatic.net/x.jpg" alt="tb"></a>
            <a href="/en/canvas/summer-boo/list?title_no=645685"><p class="subj">Summer Boo</p></a>
            <a href="/en/romance/truebeauty/list?title_no=1436"><p class="subj">дубль</p></a>
        "#;
        let out = parse_search(html, 10);
        assert_eq!(out.len(), 2);
        assert_eq!(out[0].manga_id, "romance/truebeauty/1436");
        assert_eq!(out[0].title, "True Beauty");
        assert_eq!(
            out[0].url,
            "https://www.webtoons.com/en/romance/truebeauty/list?title_no=1436"
        );
        assert_eq!(out[1].manga_id, "canvas/summer-boo/645685");
    }

    #[test]
    fn chapters_extract_episode_no_and_path() {
        let html = r#"<ul id="_listUl">
            <li><a href="/en/romance/truebeauty/episode-8/viewer?title_no=1436&episode_no=9"><span class="subj">Ep 9</span></a></li>
            <li><a href="/en/romance/truebeauty/episode-7/viewer?title_no=1436&episode_no=8"><span class="subj">Ep 8</span></a></li>
        </ul>"#;
        let ch = parse_chapters(html);
        assert_eq!(ch.len(), 2);
        assert_eq!(ch[0].number, "9");
        assert_eq!(
            ch[0].chapter_id,
            "en/romance/truebeauty/episode-8/viewer?title_no=1436&episode_no=9"
        );
        assert_eq!(ch[1].name, "Ep 8");
    }

    #[test]
    fn pages_take_data_url_and_drop_placeholder() {
        let html = r#"<div id="_imageList">
            <img class="_images" src="https://webtoons-static.pstatic.net/bg_transparency.png" data-url="https://webtoon-phinf.pstatic.net/a.jpg?type=q90">
            <img class="_images" data-url="https://webtoon-phinf.pstatic.net/b.jpg">
            <img class="_images" data-url="https://webtoons-static.pstatic.net/bg_transparency.png">
            <img class="banner" data-url="https://ads.example/x.jpg">
        </div>"#;
        let pages = parse_pages(html);
        assert_eq!(pages.len(), 2);
        assert_eq!(pages[0].index, 1);
        assert_eq!(
            pages[0].url,
            "https://webtoon-phinf.pstatic.net/a.jpg?type=q90"
        );
        assert_eq!(pages[1].url, "https://webtoon-phinf.pstatic.net/b.jpg");
        assert_eq!(pages[0].headers["Referer"], "https://www.webtoons.com");
    }
}
