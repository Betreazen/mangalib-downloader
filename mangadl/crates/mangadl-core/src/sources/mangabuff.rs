//! Адаптер mangabuff.ru — детали источника в docs/SITES.md.
//! Весь контент (список глав И полный список URL страниц) — в серверном HTML,
//! headless не нужен (в отличие от mangahub). Поток:
//! search: /search?q= (карточки `a.cards__item`);
//! chapters: /manga/<slug> (`a.chapters__item`, URL главы /<vol>/<num>);
//! pages: /manga/<slug>/<vol>/<num> (картинки в src+data-src на c<N>.mangabuff.ru).
//!
//! Тонкость: CDN-slug картинки ≠ site-slug — URL берём из HTML, не конструируем.

use std::collections::HashSet;

use async_trait::async_trait;
use scraper::{Html, Selector};

use crate::config;
use crate::error::SourceError;
use crate::http;
use crate::source::{ChapterInfo, MangaSource, PageInfo, SearchResult, SourceStatus};

use super::{base_client, referer_headers};

pub const ID: &str = "mangabuff";
pub const NAME: &str = "MangaBuff";
pub const BASE_URL: &str = "https://mangabuff.ru";
pub const NOTES: &str = "HTML-скрапинг; всё в серверном HTML. CDN-slug ≠ site-slug.";

fn selector(css: &str) -> Selector {
    Selector::parse(css).expect("валидный CSS-селектор")
}

/// Slug после маркера в href (`/manga/<slug>` -> `<slug>`), без query/подпутей.
fn seg_after<'a>(href: &'a str, marker: &str) -> Option<&'a str> {
    let rest = href.split(marker).nth(1)?;
    let end = rest.find(['/', '?', '#']).unwrap_or(rest.len());
    let s = &rest[..end];
    (!s.is_empty()).then_some(s)
}

/// (том, номер) из href главы `/manga/<slug>/<vol>/<num>`.
fn vol_num(href: &str) -> Option<(String, String)> {
    let rest = href.split("/manga/").nth(1)?;
    let rest = rest
        .split(['?', '#'])
        .next()
        .unwrap_or(rest)
        .trim_end_matches('/');
    let parts: Vec<&str> = rest.split('/').collect();
    if parts.len() < 3 {
        return None;
    }
    let vol = parts[parts.len() - 2];
    let num = parts[parts.len() - 1];
    let numlike = |s: &str| !s.is_empty() && s.bytes().all(|b| b.is_ascii_digit() || b == b'.');
    (numlike(vol) && numlike(num)).then(|| (vol.to_string(), num.to_string()))
}

/// URL из `background-image: url('…')`; относительный -> абсолютный.
fn bg_url(style: &str) -> Option<String> {
    let rest = &style[style.find("url(")? + 4..];
    let rest = rest.trim_start_matches(['\'', '"', ' ']);
    let end = rest.find([')', '\'', '"'])?;
    let u = rest[..end].trim();
    if u.is_empty() {
        return None;
    }
    Some(if u.starts_with("http") {
        u.to_string()
    } else {
        format!("{BASE_URL}{u}")
    })
}

/// Карточки поиска `a.cards__item` -> SearchResult (slug/title/cover/url).
pub fn parse_search(html: &str, limit: usize) -> Vec<SearchResult> {
    let doc = Html::parse_document(html);
    let name_sel = selector(".cards__name");
    let img_sel = selector(".cards__img");
    let mut seen: HashSet<String> = HashSet::new();
    let mut out = Vec::new();
    for a in doc.select(&selector("a.cards__item")) {
        let Some(slug) = a.value().attr("href").and_then(|h| seg_after(h, "/manga/")) else {
            continue;
        };
        if !seen.insert(slug.to_string()) {
            continue;
        }
        let title = a
            .select(&name_sel)
            .next()
            .map(|n| n.text().collect::<String>().trim().to_string())
            .filter(|s| !s.is_empty())
            .unwrap_or_else(|| slug.to_string());
        let cover = a
            .select(&img_sel)
            .next()
            .and_then(|i| i.value().attr("style"))
            .and_then(bg_url)
            .unwrap_or_default();
        out.push(SearchResult {
            source_id: ID.into(),
            manga_id: slug.into(),
            title,
            url: format!("{BASE_URL}/manga/{slug}"),
            cover,
            ..Default::default()
        });
        if out.len() >= limit {
            break;
        }
    }
    out
}

/// Список глав `a.chapters__item` -> ChapterInfo, дедуп по (том,номер),
/// порядок по возрастанию (на сайте свежие сверху).
pub fn parse_chapters(html: &str) -> Vec<ChapterInfo> {
    let doc = Html::parse_document(html);
    let name_sel = selector(".chapters__name");
    let mut seen: HashSet<(String, String)> = HashSet::new();
    let mut out = Vec::new();
    for a in doc.select(&selector("a.chapters__item")) {
        let Some((volume, number)) = a.value().attr("href").and_then(vol_num) else {
            continue;
        };
        if !seen.insert((volume.clone(), number.clone())) {
            continue;
        }
        let name = a
            .select(&name_sel)
            .next()
            .map(|n| n.text().collect::<String>().trim().to_string())
            .unwrap_or_default();
        out.push(ChapterInfo {
            chapter_id: format!("{volume}/{number}"),
            volume,
            number,
            name,
            ..Default::default()
        });
    }
    out.reverse();
    out
}

/// Картинки читалки: src/data-src на `mangabuff.ru/chapters/…` как есть (с ?ts).
pub fn parse_pages(html: &str) -> Vec<PageInfo> {
    let doc = Html::parse_document(html);
    let mut out = Vec::new();
    for img in doc.select(&selector("img")) {
        let v = img.value();
        let Some(url) = [v.attr("data-src"), v.attr("src")]
            .into_iter()
            .flatten()
            .find(|u| u.contains("mangabuff.ru/chapters/"))
        else {
            continue;
        };
        out.push(PageInfo {
            index: out.len() as u32 + 1,
            url: url.to_string(),
            headers: referer_headers(BASE_URL),
            ..Default::default()
        });
    }
    out
}

pub struct MangaBuffSource {
    client: reqwest::Client,
    policy: http::RetryPolicy,
}

impl MangaBuffSource {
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
impl MangaSource for MangaBuffSource {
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
        // unverified до live-прогона `test-source mangabuff`.
        SourceStatus::Unverified
    }

    async fn search(&self, query: &str, limit: usize) -> Result<Vec<SearchResult>, SourceError> {
        let q = vec![("q".to_string(), query.to_string())];
        let raw = self.get_text(&format!("{BASE_URL}/search"), &q).await?;
        Ok(parse_search(&raw, limit))
    }

    async fn get_chapters(&self, manga_id: &str) -> Result<Vec<ChapterInfo>, SourceError> {
        let raw = self
            .get_text(&format!("{BASE_URL}/manga/{manga_id}"), &[])
            .await?;
        Ok(parse_chapters(&raw))
    }

    async fn get_pages(
        &self,
        manga_id: &str,
        chapter: &ChapterInfo,
    ) -> Result<Vec<PageInfo>, SourceError> {
        let raw = self
            .get_text(
                &format!("{BASE_URL}/manga/{manga_id}/{}", chapter.chapter_id),
                &[],
            )
            .await?;
        Ok(parse_pages(&raw))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn search_extracts_slug_title_and_skips_header_links() {
        let html = r#"
            <a href="/manga/top" class="header-link">Топ</a>
            <a href="https://mangabuff.ru/manga/nenasytnyi-berserk" class="cards__item" data-id="24385">
                <div class="cards__img" style="background-image: url('/x180/img/manga/posters/nenasytnyi-berserk.jpg?1')"></div>
                <div class="cards__name">Ненасытный Берсерк</div>
            </a>
            <a href="/manga/nenasytnyi-berserk" class="cards__item"><div class="cards__name">дубль</div></a>
        "#;
        let out = parse_search(html, 10);
        assert_eq!(out.len(), 1);
        assert_eq!(out[0].manga_id, "nenasytnyi-berserk");
        assert_eq!(out[0].title, "Ненасытный Берсерк");
        assert_eq!(out[0].url, "https://mangabuff.ru/manga/nenasytnyi-berserk");
        assert_eq!(
            out[0].cover,
            "https://mangabuff.ru/x180/img/manga/posters/nenasytnyi-berserk.jpg?1"
        );
    }

    #[test]
    fn chapters_dedupe_hot_block_and_ascend() {
        // hot-блок дублирует главу 104; ждём уникальные, по возрастанию.
        let html = r#"
            <a href="/manga/radi-belosnezhki/1/104" class="hot-chapters__item"><div class="chapters__name"></div></a>
            <a href="https://mangabuff.ru/manga/radi-belosnezhki/1/104" class="chapters__item">
                <div class="chapters__value">Глава <span>104</span></div><div class="chapters__name"></div>
            </a>
            <a href="/manga/radi-belosnezhki/1/103" class="chapters__item"><div class="chapters__name">Финал</div></a>
        "#;
        let ch = parse_chapters(html);
        assert_eq!(ch.len(), 2);
        assert_eq!(ch[0].chapter_id, "1/103");
        assert_eq!(ch[0].name, "Финал");
        assert_eq!((ch[1].volume.as_str(), ch[1].number.as_str()), ("1", "104"));
    }

    #[test]
    fn pages_take_cdn_images_from_src_and_data_src_keep_query() {
        let html = r#"<div class="reader">
            <img src="https://c3.mangabuff.ru/chapters/baegseol/1/104/1-abc.jpeg?1784544719">
            <img data-src="https://c3.mangabuff.ru/chapters/baegseol/1/104/4-def.jpeg?1784544719">
            <img data-src="/img/avatar.png">
            <img src="https://ads.example/banner.png">
        </div>"#;
        let pages = parse_pages(html);
        assert_eq!(pages.len(), 2);
        assert_eq!(pages[0].index, 1);
        assert_eq!(
            pages[0].url,
            "https://c3.mangabuff.ru/chapters/baegseol/1/104/1-abc.jpeg?1784544719"
        );
        assert_eq!(pages[1].index, 2);
        assert_eq!(pages[0].headers["Referer"], "https://mangabuff.ru/");
    }
}
