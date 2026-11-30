//! Адаптер mangahub.ru — порт `mangalib_dl/sources/mangahub.py`.
//! Публичного JSON API нет — парсим HTML (`scraper` вместо регэкспов Python,
//! поведение 1:1). Поиск: /suggestions?query (ссылки /title/<slug>);
//! главы: /title/<slug>/chapters (ссылки /read/<id> + «Том/Глава»);
//! страницы: /read/<id> (картинки в data-src).
//!
//! Скрапинг хрупкий по своей природе: при смене вёрстки селекторы могут
//! перестать ловить. Известное (2026-07-18): сайт увёл список глав в
//! лениво-подгружаемый webpack-компонент — серверный HTML пуст, JSON-эндпоинта
//! нет. Список глав добываем через headless-мост (docs/ARCHITECTURE.md, «Headless-мост»):
//! webview рендерит страницу, готовый HTML разбирает прежний `parse_chapters`.

use std::collections::HashSet;
use std::sync::Arc;

use async_trait::async_trait;
use scraper::{Html, Selector};

use crate::bridge::{self, headless_required, BridgeRequest, HeadlessBridge};
use crate::config;
use crate::error::SourceError;
use crate::http;
use crate::source::{ChapterInfo, MangaSource, PageInfo, SearchResult};

use super::{base_client, referer_headers};

pub const ID: &str = "mangahub";
pub const NAME: &str = "MangaHub.ru";
pub const BASE_URL: &str = "https://mangahub.ru";
pub const NOTES: &str = "HTML-скрапинг; список глав рендерит JS — через headless-мост (GUI).";

/// Список глав отрисован, когда появились ссылки на читалку (риск:
/// селектор в константе, чтобы чинить смену вёрстки в одном месте).
const CHAPTERS_READY_SELECTOR: &str = r#"a[href^="/read/"]"#;
/// Рендер SPA + догрузка webpack-чанков — даём браузеру до 25 секунд.
const BRIDGE_TIMEOUT_MS: u64 = 25_000;

fn selector(css: &str) -> Selector {
    Selector::parse(css).expect("валидный CSS-селектор")
}

/// Число после метки («Том 72», «Глава 700.5») — аналог `Том\s*([\d.]+)`.
/// Ищем и режем ОДНУ и ту же lowercase-копию: to_lowercase() меняет длину
/// в байтах («İ» → «i̇»), офсет из копии на оригинале — паника на срезе.
fn grab_num(text: &str, label: &str) -> Option<String> {
    let hay = text.to_lowercase();
    let needle = label.to_lowercase();
    let pos = hay.find(&needle)?;
    let rest = hay[pos + needle.len()..].trim_start();
    let num: String = rest
        .chars()
        .take_while(|c| c.is_ascii_digit() || *c == '.')
        .collect();
    (!num.is_empty()).then_some(num)
}

/// Разбор HTML подсказок поиска: ссылки /title/<slug> + первый текстовый
/// фрагмент от 2 символов как название (аналог `([^<]{2,120})`).
pub fn parse_search(html: &str, limit: usize) -> Vec<SearchResult> {
    let doc = Html::parse_document(html);
    let mut seen: HashSet<String> = HashSet::new();
    let mut out = Vec::new();
    for a in doc.select(&selector(r#"a[href^="/title/"]"#)) {
        let Some(href) = a.value().attr("href") else {
            continue;
        };
        let slug = &href["/title/".len()..];
        if slug.is_empty() || slug.contains('/') || !seen.insert(slug.to_string()) {
            continue;
        }
        let name = a
            .text()
            .map(str::trim)
            .find(|t| t.chars().count() >= 2)
            .unwrap_or_default()
            .to_string();
        out.push(SearchResult {
            source_id: ID.into(),
            manga_id: slug.into(),
            title: if name.is_empty() { slug.into() } else { name },
            url: format!("{BASE_URL}/title/{slug}"),
            ..Default::default()
        });
        if out.len() >= limit {
            break;
        }
    }
    out
}

/// Разбор HTML списка глав: ссылки /read/<id> с текстом «Том X … Глава Y».
/// На сайте главы идут сверху вниз (свежие первыми) — возвращаем по возрастанию.
pub fn parse_chapters(html: &str) -> Vec<ChapterInfo> {
    let doc = Html::parse_document(html);
    let mut out = Vec::new();
    for a in doc.select(&selector(r#"a[href^="/read/"]"#)) {
        let Some(href) = a.value().attr("href") else {
            continue;
        };
        let id = &href["/read/".len()..];
        if id.is_empty() || !id.bytes().all(|b| b.is_ascii_digit()) {
            continue;
        }
        let text: String = a.text().collect::<Vec<_>>().join(" ");
        let (Some(volume), Some(number)) = (grab_num(&text, "Том"), grab_num(&text, "Глава"))
        else {
            continue;
        };
        out.push(ChapterInfo {
            chapter_id: id.into(),
            volume,
            number,
            ..Default::default()
        });
    }
    out.reverse();
    out
}

/// Разбор HTML читалки: data-src="//…(png|jpg|jpeg|webp)…" -> https-URL.
pub fn parse_pages(html: &str) -> Vec<PageInfo> {
    let doc = Html::parse_document(html);
    let mut out = Vec::new();
    for el in doc.select(&selector("[data-src]")) {
        let Some(src) = el.value().attr("data-src") else {
            continue;
        };
        let lower = src.to_lowercase();
        if !src.starts_with("//")
            || ![".png", ".jpg", ".jpeg", ".webp"]
                .iter()
                .any(|ext| lower.contains(ext))
        {
            continue;
        }
        out.push(PageInfo {
            index: out.len() as u32 + 1,
            url: format!("https:{src}"),
            headers: referer_headers(BASE_URL),
            ..Default::default()
        });
    }
    out
}

pub struct MangaHubSource {
    client: reqwest::Client,
    policy: http::RetryPolicy,
    bridge: Option<Arc<dyn HeadlessBridge>>,
}

impl MangaHubSource {
    pub fn new(token: Option<String>) -> Self {
        Self {
            client: base_client(config::USER_AGENT, token.as_deref()),
            policy: http::RetryPolicy::default(),
            bridge: bridge::global(),
        }
    }

    /// Подменить мост (тесты; GUI ставит общий через `bridge::set_global`).
    pub fn with_bridge(mut self, bridge: Option<Arc<dyn HeadlessBridge>>) -> Self {
        self.bridge = bridge;
        self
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
impl MangaSource for MangaHubSource {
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
        let q = vec![("query".to_string(), query.to_string())];
        let raw = self
            .get_text(&format!("{BASE_URL}/suggestions"), &q)
            .await?;
        Ok(parse_search(&raw, limit))
    }

    async fn get_chapters(&self, manga_id: &str) -> Result<Vec<ChapterInfo>, SourceError> {
        let url = format!("{BASE_URL}/title/{manga_id}/chapters");
        // Сначала обычный HTTP: до 2026-07 сервер отдавал готовый список — если
        // сайт вернёт SSR, мост (и GUI) снова не нужны, в т.ч. в CLI.
        let raw = self.get_text(&url, &[]).await?;
        let plain = parse_chapters(&raw);
        if !plain.is_empty() {
            return Ok(plain);
        }
        let Some(bridge) = &self.bridge else {
            return Err(headless_required(
                NAME,
                "список глав рендерит браузерный JS",
            ));
        };
        let html = bridge
            .run(BridgeRequest {
                url: url.clone(),
                wait_selector: Some(CHAPTERS_READY_SELECTOR.into()),
                fetch: None,
                timeout_ms: BRIDGE_TIMEOUT_MS,
            })
            .await?;
        crate::record::tap(&format!("{url}#bridge"), &html);
        let out = parse_chapters(&html);
        if out.is_empty() {
            // Лицензионный тайтл: сайт рендерит плашку вместо списка (live 2026-07-20).
            if html.contains("по требованию правообладателя") {
                return Err(SourceError::Parse(
                    NAME.into(),
                    "главы удалены по требованию правообладателя (лицензия)".into(),
                ));
            }
            // Пустой результат — явная ошибка, не тихий 0.
            return Err(SourceError::Parse(
                NAME.into(),
                "мост вернул страницу без ссылок /read/ — вёрстка сменилась?".into(),
            ));
        }
        Ok(out)
    }

    async fn get_pages(
        &self,
        _manga_id: &str,
        chapter: &ChapterInfo,
    ) -> Result<Vec<PageInfo>, SourceError> {
        let raw = self
            .get_text(&format!("{BASE_URL}/read/{}", chapter.chapter_id), &[])
            .await?;
        Ok(parse_pages(&raw))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn chapters_capture_vol_num_and_ascend() {
        // Порт test_mangahub_row_regex_captures_vol_num (валидный HTML для DOM).
        let html = r#"<html><body>
            <a href="/read/179917" class="c"><span>Том 72</span><span>Глава 700</span></a>
            <a href="/read/179901"><span>Том 72</span><span>Глава 699.5</span></a>
            <a href="/read/179900">без тома и главы</a>
        </body></html>"#;
        let chapters = parse_chapters(html);
        assert_eq!(chapters.len(), 2);
        // reverse: последняя строка сайта (самая старая) становится первой.
        assert_eq!(chapters[0].chapter_id, "179901");
        assert_eq!(chapters[0].number, "699.5");
        assert_eq!(chapters[1].chapter_id, "179917");
        assert_eq!(
            (chapters[1].volume.as_str(), chapters[1].number.as_str()),
            ("72", "700")
        );
    }

    #[test]
    fn grab_num_survives_length_changing_lowercase() {
        // «İ» (U+0130) при to_lowercase() растёт с 2 до 3 байт: старый код
        // резал оригинал офсетом из копии — паника на не-границе UTF-8.
        assert_eq!(grab_num("İГлаваГлава5", "Глава"), None); // не паникует
        assert_eq!(grab_num("Том 72", "Том"), Some("72".into()));
        assert_eq!(grab_num("ГЛАВА 700.5", "Глава"), Some("700.5".into()));
        assert_eq!(grab_num("без числа", "Глава"), None);
    }

    #[test]
    fn pages_take_protocol_relative_images_only() {
        // Порт test_mangahub_img_regex.
        let html = r#"<div>
            <img data-src="//rr2.statichub.org/uploads/media/scan/a.png">
            <img data-src="https://ads.example/banner.png">
            <img data-src="//cdn.example/not-an-image.txt">
        </div>"#;
        let pages = parse_pages(html);
        assert_eq!(pages.len(), 1);
        assert_eq!(
            pages[0].url,
            "https://rr2.statichub.org/uploads/media/scan/a.png"
        );
        assert_eq!(pages[0].headers["Referer"], "https://mangahub.ru/");
    }

    #[test]
    fn search_extracts_slug_and_name() {
        // Порт test_mangahub_title_regex_extracts_slug_and_name.
        let html = r#"<a href="/title/naruto_1999" class="x"><img><div>Наруто</div></a>
                      <a href="/title/naruto_1999"><div>дубль</div></a>
                      <a href="/title/x/edit"><div>подстраница</div></a>"#;
        let out = parse_search(html, 10);
        assert_eq!(out.len(), 1);
        assert_eq!(out[0].manga_id, "naruto_1999");
        assert_eq!(out[0].title, "Наруто");
    }
}
