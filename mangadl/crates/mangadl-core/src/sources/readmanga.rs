//! Адаптер ReadManga (зеркало a.zazaza.me) / mintmanga (движок GroupLE) — детали источника
//! в docs/SITES.md. Селекторы/алгоритм читалки сверены по
//! keiyoushi/extensions-source `GroupLe.kt`. JSON API нет — HTML-скрап + разбор
//! JS-массива картинок `rm_h.readerInit(...)`. Поток:
//! search: /search/advancedResults?q= (карточки `div.tile`);
//! chapters: /{slug} (строки `tr.item-row`, номер = data-num/10, том из href);
//! pages: /{chapter_href}?d={user_hash}&mtr=true (массив в `rm_h.readerInit`).
//!
//! За сайтом DDoS-Guard; Cookie из tokens.json[readmanga] шлём всегда (вход,
//! 18+). Зеркало a.zazaza.me 2026-11-30 отдаёт поиск/тайтл/главу и без куки.
//! Сессия ротируется (Spring remember-me): куки идут через общий jar
//! `session_jar`, ответные `Set-Cookie` сохраняются, а не теряются.
//! Офлайн-тесты parse_* на фикстурах; live — `test-source readmanga`.

use std::collections::HashSet;

use async_trait::async_trait;
use scraper::{Html, Selector};

use crate::config;
use crate::error::SourceError;
use crate::http;
use crate::source::{ChapterInfo, MangaSource, PageInfo, SearchResult, SourceStatus};

use super::{referer_headers, rotating_client, JSON_ACCEPT};

pub const ID: &str = "readmanga";
pub const NAME: &str = "ReadManga / MintManga";
// Домен ротируется. 2026-11-30 рабочее зеркало — `a.zazaza.me` (GroupLe
// siteId=1, так его подписывает grouple.co); `readmanga.ru` → `1.readmanga.club`
// (siteId=13) отвечает NOT FOUND на всё, кроме `/internal/auth`.
pub const BASE_URL: &str = "https://a.zazaza.me";
pub const NOTES: &str = "GroupLE HTML; DDoS-Guard + сессия (Cookie обязателен).";

fn selector(css: &str) -> Selector {
    Selector::parse(css).expect("валидный CSS-селектор")
}

/// Первый сегмент пути href (slug тайтла), без схемы/хоста/query.
fn slug_from_href(href: &str) -> &str {
    let rest = match href.find("://") {
        Some(i) => match href[i + 3..].find('/') {
            Some(j) => &href[i + 3 + j + 1..],
            None => "",
        },
        None => href.trim_start_matches('/'),
    };
    rest.split(['/', '?', '#']).next().unwrap_or("")
}

/// Относительный путь (для chapter_id): абсолютный href -> обрезаем схему+хост.
fn to_path(href: &str) -> String {
    if let Some(i) = href.find("://") {
        match href[i + 3..].find('/') {
            Some(j) => href[i + 3 + j..].to_string(),
            None => "/".into(),
        }
    } else if href.starts_with('/') {
        href.to_string()
    } else {
        format!("/{href}")
    }
}

/// Обложка к абсолютному URL + миниатюра `_p.` -> полный размер.
fn absolutize_cover(src: &str) -> String {
    let full = src.replace("_p.", ".");
    if full.starts_with("http") {
        full
    } else if let Some(rest) = full.strip_prefix("//") {
        format!("https://{rest}")
    } else {
        format!("{BASE_URL}{full}")
    }
}

/// Номер главы: data-num / 10 с нормализацией (7005 -> "700.5", 7000 -> "700").
fn num_from_data_num(s: &str) -> String {
    match s.trim().parse::<f64>() {
        Ok(v) => {
            let n = v / 10.0;
            if n.fract() == 0.0 {
                format!("{}", n as i64)
            } else {
                format!("{n}")
            }
        }
        Err(_) => String::new(),
    }
}

/// Том из href: сегмент `vol{N}` -> "N" (или "" если нет).
fn vol_from_href(href: &str) -> String {
    href.split('/')
        .find_map(|seg| {
            seg.strip_prefix("vol")
                .filter(|d| !d.is_empty() && d.bytes().all(|b| b.is_ascii_digit()))
        })
        .unwrap_or_default()
        .to_string()
}

/// Карточки поиска `div.tile` -> SearchResult (slug/title/cover).
pub fn parse_search(html: &str, limit: usize) -> Vec<SearchResult> {
    let doc = Html::parse_document(html);
    let link_sel = selector("h3 a");
    let img_sel = selector("img.lazy");
    let mut seen: HashSet<String> = HashSet::new();
    let mut out = Vec::new();
    for tile in doc.select(&selector("div.tile")) {
        let Some(a) = tile.select(&link_sel).next() else {
            continue;
        };
        let Some(href) = a.value().attr("href") else {
            continue;
        };
        let slug = slug_from_href(href);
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
        let cover = tile
            .select(&img_sel)
            .next()
            .and_then(|i| i.value().attr("data-original"))
            .map(absolutize_cover)
            .unwrap_or_default();
        out.push(SearchResult {
            source_id: ID.into(),
            manga_id: slug.into(),
            title,
            url: format!("{BASE_URL}/{slug}"),
            cover,
            ..Default::default()
        });
        if out.len() >= limit {
            break;
        }
    }
    out
}

/// Строки глав `tr.item-row` со страницы тайтла -> ChapterInfo.
/// Строки без валидной `td.date` (будущие/платные-заглушки) пропускаются.
pub fn parse_chapters(html: &str) -> Vec<ChapterInfo> {
    let doc = Html::parse_document(html);
    let link_sel = selector("a.chapter-link");
    let title_sel = selector("td.item-title");
    let date_sel = selector("td.date");
    let mut out = Vec::new();
    for row in doc.select(&selector("tr.item-row")) {
        let Some(a) = row.select(&link_sel).next() else {
            continue;
        };
        // должна быть td.date без класса text-info (иначе — будущая/платная).
        let has_valid_date = row.select(&date_sel).any(|td| {
            !td.value()
                .attr("class")
                .unwrap_or_default()
                .split_whitespace()
                .any(|c| c == "text-info")
        });
        if !has_valid_date {
            continue;
        }
        let Some(href) = a.value().attr("href") else {
            continue;
        };
        let number = row
            .select(&title_sel)
            .next()
            .and_then(|td| td.value().attr("data-num"))
            .map(num_from_data_num)
            .unwrap_or_default();
        let name = a
            .text()
            .collect::<String>()
            .trim()
            .trim_end_matches(" новое")
            .trim()
            .to_string();
        let team = a
            .value()
            .attr("title")
            .unwrap_or_default()
            .trim()
            .to_string();
        out.push(ChapterInfo {
            chapter_id: to_path(href),
            volume: vol_from_href(href),
            number,
            name,
            team,
            branch_id: None,
            paid: false,
        });
    }
    out
}

/// `user_hash` из `<script>` (для параметра `d=` читалки): первая строка в
/// кавычках после `user_hash`.
pub fn extract_user_hash(html: &str) -> Option<String> {
    let after = &html[html.find("user_hash")?..];
    let start = after.find('\'')? + 1;
    let rest = &after[start..];
    let end = rest.find('\'')?;
    let h = &rest[..end];
    (!h.is_empty()).then(|| h.to_string())
}

/// Читаем строку в кавычках `q` с позиции i; -> (содержимое, индекс после закрывающей).
/// ponytail: без обработки экранирования — URL читалки кавычек не содержат.
fn read_quoted(s: &[u8], i: usize, q: u8) -> Option<(String, usize)> {
    if i >= s.len() || s[i] != q {
        return None;
    }
    let start = i + 1;
    let mut j = start;
    while j < s.len() && s[j] != q {
        j += 1;
    }
    if j >= s.len() {
        return None;
    }
    Some((String::from_utf8_lossy(&s[start..j]).into_owned(), j + 1))
}

/// Тройки картинок `'p0','p1',"p2"` из аргумента `rm_h.readerInit(...)`.
fn parse_image_array(arr: &str) -> Vec<(String, String, String)> {
    let s = arr.as_bytes();
    let mut out = Vec::new();
    let mut i = 0;
    while i < s.len() {
        if s[i] == b'\'' {
            if let Some((p0, j)) = read_quoted(s, i, b'\'') {
                if j < s.len() && s[j] == b',' {
                    if let Some((p1, k)) = read_quoted(s, j + 1, b'\'') {
                        if k < s.len() && s[k] == b',' {
                            if let Some((p2, m)) = read_quoted(s, k + 1, b'"') {
                                out.push((p0, p1, p2));
                                i = m;
                                continue;
                            }
                        }
                    }
                }
            }
        }
        i += 1;
    }
    out
}

/// Сборка URL картинки из трёх частей (порт правил GroupLe.kt).
fn build_page_url(p0: &str, p1: &str, p2: &str) -> String {
    let mut url = if p1.is_empty() && p2.starts_with("/static/") {
        format!("{BASE_URL}{p2}")
    } else if p1.ends_with("/manga/") {
        format!("{p0}{p2}")
    } else {
        format!("{p1}{p0}{p2}")
    };
    if !url.contains("://") {
        url = format!("https:{url}");
    }
    if url.contains("one-way.work") {
        if let Some(q) = url.find('?') {
            url.truncate(q);
        }
    }
    url.replace("//resh", "//h")
}

/// Страницы из HTML читалки. Поддержаны оба маркера; платная глава -> Locked.
pub fn parse_pages(html: &str) -> Result<Vec<PageInfo>, SourceError> {
    let start = ["rm_h.readerInit(", "rm_h.readerDoInit("]
        .iter()
        .find_map(|m| html.find(m).map(|p| p + m.len()));
    let Some(start) = start else {
        if html.contains("purchase-form") || html.contains("class=\"alert") {
            return Err(SourceError::Locked(NAME.into()));
        }
        return Err(SourceError::Parse(
            NAME.into(),
            "массив читалки не найден (обновить адаптер?)".into(),
        ));
    };
    let end = html[start..]
        .find(");")
        .map(|e| start + e)
        .unwrap_or(html.len());
    Ok(parse_image_array(&html[start..end])
        .iter()
        .enumerate()
        .map(|(i, (p0, p1, p2))| PageInfo {
            index: (i + 1) as u32,
            url: build_page_url(p0, p1, p2),
            headers: referer_headers(BASE_URL),
            ..Default::default()
        })
        .collect())
}

pub struct ReadMangaSource {
    client: reqwest::Client,
    policy: http::RetryPolicy,
}

impl ReadMangaSource {
    pub fn new(token: Option<String>) -> Self {
        Self {
            client: rotating_client(
                ID,
                BASE_URL,
                config::USER_AGENT,
                token.as_deref(),
                JSON_ACCEPT,
                crate::session_jar::sink_installed(),
            ),
            policy: http::RetryPolicy::default(),
        }
    }

    async fn get_text(&self, url: &str, query: &[(String, String)]) -> Result<String, SourceError> {
        // Referer обязателен на всех запросах (DDoS-Guard/CDN).
        let headers = referer_headers(BASE_URL);
        let resp = http::request_with_retries(
            &self.client,
            reqwest::Method::GET,
            url,
            Some(query),
            Some(&headers),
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
impl MangaSource for ReadMangaSource {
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
        let q = vec![
            ("q".to_string(), query.to_string()),
            ("offset".to_string(), "0".to_string()),
        ];
        let raw = self
            .get_text(&format!("{BASE_URL}/search/advancedResults"), &q)
            .await?;
        Ok(parse_search(&raw, limit))
    }

    async fn get_chapters(&self, manga_id: &str) -> Result<Vec<ChapterInfo>, SourceError> {
        let raw = self
            .get_text(&format!("{BASE_URL}/{manga_id}"), &[])
            .await?;
        Ok(parse_chapters(&raw))
    }

    async fn get_pages(
        &self,
        manga_id: &str,
        chapter: &ChapterInfo,
    ) -> Result<Vec<PageInfo>, SourceError> {
        // Вариант (а): user_hash со страницы тайтла (+1 запрос),
        // затем читалка с ?d={hash}&mtr=true (mtr снимает возрастную заглушку).
        let title = self
            .get_text(&format!("{BASE_URL}/{manga_id}"), &[])
            .await?;
        let mut q = vec![("mtr".to_string(), "true".to_string())];
        if let Some(hash) = extract_user_hash(&title) {
            q.push(("d".to_string(), hash));
        }
        let url = format!("{BASE_URL}{}", chapter.chapter_id);
        let raw = self.get_text(&url, &q).await?;
        parse_pages(&raw)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn search_extracts_slug_title_cover_dedup() {
        let html = r#"
            <div class="tile">
              <h3><a href="https://readmanga.ru/berserk" title="Берсерк">Берсерк</a></h3>
              <img class="lazy" data-original="//t1.zazaza.me/posters/berserk_p.jpg">
            </div>
            <div class="tile">
              <h3><a href="/berserk" title="дубль">дубль</a></h3>
            </div>
            <div class="tile">
              <h3><a href="/vinland-saga/" title="Винланд">Винланд</a></h3>
              <img class="lazy" data-original="/static/posters/vs_p.png">
            </div>
        "#;
        let out = parse_search(html, 10);
        assert_eq!(out.len(), 2);
        assert_eq!(out[0].manga_id, "berserk");
        assert_eq!(out[0].title, "Берсерк");
        assert_eq!(out[0].url, "https://a.zazaza.me/berserk"); // ссылка — на текущее зеркало
        assert_eq!(out[0].cover, "https://t1.zazaza.me/posters/berserk.jpg");
        assert_eq!(out[1].manga_id, "vinland-saga");
        assert_eq!(out[1].cover, "https://a.zazaza.me/static/posters/vs.png");
    }

    #[test]
    fn chapters_read_num_vol_team_skip_invalid() {
        let html = r#"<table>
            <tr class="item-row">
              <td class="item-title" data-num="7005"><a class="chapter-link" href="/berserk/vol72/700.5" title="Team X">Том 72 - Глава 700.5 новое</a></td>
              <td class="date">20.07.26</td>
            </tr>
            <tr class="item-row">
              <td class="item-title" data-num="7000"><a class="chapter-link" href="/berserk/vol72/700" title="Team Y">Глава 700</a></td>
              <td class="date text-info">скоро</td>
            </tr>
        </table>"#;
        let ch = parse_chapters(html);
        // вторая строка отброшена (td.date text-info).
        assert_eq!(ch.len(), 1);
        assert_eq!(ch[0].chapter_id, "/berserk/vol72/700.5");
        assert_eq!(
            (ch[0].volume.as_str(), ch[0].number.as_str()),
            ("72", "700.5")
        );
        assert_eq!(ch[0].name, "Том 72 - Глава 700.5");
        assert_eq!(ch[0].team, "Team X");
        assert_eq!(ch[0].branch_id, None);
    }

    #[test]
    fn user_hash_extracted() {
        let html = r#"<script> var user_hash = 'abc123def'; </script>"#;
        assert_eq!(extract_user_hash(html), Some("abc123def".to_string()));
        assert_eq!(extract_user_hash("<script>nope</script>"), None);
    }

    #[test]
    fn pages_reader_init_all_url_branches() {
        let html = r#"<script>rm_h.readerInit( [
            ['https://t7.one-way.work/auto/12/','',"0.jpg?token=x",859,1214],
            ['//resh5.zazaza.me/auto/','',"1.jpg",800,1200],
            ['x','',"/static/manga/2.jpg",100,100],
            ['https://t3.zazaza.me/auto/','//cdn.example/manga/',"3.jpg",100,100]
        ] , 0, false);</script>"#;
        let pages = parse_pages(html).expect("разобрано");
        let urls: Vec<&str> = pages.iter().map(|p| p.url.as_str()).collect();
        assert_eq!(
            urls,
            vec![
                "https://t7.one-way.work/auto/12/0.jpg", // one-way.work: query срезан
                "https://h5.zazaza.me/auto/1.jpg",       // protocol-relative + //resh->//h
                "https://a.zazaza.me/static/manga/2.jpg", // /static/ от base
                "https://t3.zazaza.me/auto/3.jpg",       // p1 .../manga/ -> p0+p2
            ]
        );
        assert_eq!(pages[0].index, 1);
        assert_eq!(pages[0].headers["Referer"], "https://a.zazaza.me/");
    }

    #[test]
    fn pages_reader_do_init_marker_supported() {
        let html = r#"rm_h.readerDoInit( [['//t1.zazaza.me/a/','',"9.jpg",1,1]] );"#;
        let pages = parse_pages(html).expect("разобрано");
        assert_eq!(pages.len(), 1);
        assert_eq!(pages[0].url, "https://t1.zazaza.me/a/9.jpg");
    }

    #[test]
    fn paid_chapter_is_locked() {
        let html = r#"<div><form class="purchase-form">купить</form></div>"#;
        let err = parse_pages(html).expect_err("платная");
        assert!(matches!(err, SourceError::Locked(_)));
    }
}
