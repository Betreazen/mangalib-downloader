//! Адаптер com-x.life (движок DLE) — детали источника в docs/SITES.md.
//! Эндпоинты сверены по референсу `smutchev/comx-downloader` + живой разведкой. Поток:
//! search: GET /search/{query} (карточки `h3.readed__title a`, manga_id = сегмент
//!   URL тайтла `12345-slug.html`);
//! chapters: GET /{manga_id} — список глав в JS `window.__DATA__`;
//! pages: глава = ОДИН архив (POST chapters/download) -> одна PageInfo с URL
//!   архива; распаковку ZIP в страницы 001..N делает `download.rs` (по сигнатуре
//!   PK) — god-node `source.rs` НЕ трогали.
//!
//! ВАЖНО: скачивание архива требует РЕАЛЬНОГО ЛОГИНА на com-x.life — без него
//! `chapters/download` отвечает `success:false` («только авторизованным») ->
//! `get_pages` возвращает AuthRequired. Токен-кука должна быть от вошедшего
//! аккаунта. search/chapters работают и без логина. За сайтом Cloudflare —
//! нужен полный набор кук (иначе «Just a moment…»); reqwest сам gzip/brotli
//! декодирует. Статус — Unverified.

use std::collections::{HashMap, HashSet};

use async_trait::async_trait;
use scraper::{Html, Selector};
use serde_json::Value;

use crate::config;
use crate::error::SourceError;
use crate::http;
use crate::source::{ChapterInfo, MangaSource, PageInfo, SearchResult, SourceStatus};

use super::{base_client, py_str, py_str_or_empty, referer_headers, str_or_empty};

pub const ID: &str = "comx";
pub const NAME: &str = "Com-x.life";
pub const BASE_URL: &str = "https://com-x.life";
pub const NOTES: &str =
    "DLE; глава = ZIP-архив (распаковывается при скачке); нужен логин на com-x.life.";

fn selector(css: &str) -> Selector {
    Selector::parse(css).expect("валидный CSS-селектор")
}

/// Последний сегмент пути `…/12345-slug.html` -> "12345-slug.html" (это manga_id:
/// самодостаточно для get_chapters по URL тайтла, news_id извлекаем из начала).
fn story_seg(href: &str) -> Option<&str> {
    let seg = href.trim_end_matches('/').rsplit('/').next()?;
    (seg.contains('-') && seg.ends_with(".html") && seg.chars().next()?.is_ascii_digit())
        .then_some(seg)
}

/// Числовой DLE-id (news_id) из сегмента/href `12345-slug.html` -> "12345".
fn news_id(seg: &str) -> Option<String> {
    let id = seg.rsplit('/').next()?.split('-').next()?;
    (!id.is_empty() && id.bytes().all(|b| b.is_ascii_digit())).then(|| id.to_string())
}

fn absolutize(href: &str) -> String {
    if href.starts_with("http") {
        href.to_string()
    } else if href.starts_with('/') {
        format!("{BASE_URL}{href}")
    } else {
        format!("{BASE_URL}/{href}")
    }
}

fn numlike(s: &str) -> bool {
    !s.is_empty() && s.bytes().all(|b| b.is_ascii_digit() || b == b'.')
}

/// Разбор `title` главы `"<vol> - <ch> <name>"` -> (том, номер, имя).
/// None, если формат не совпал (тогда номер берётся из number/posi).
fn parse_title(title: &str) -> Option<(String, String, String)> {
    let (left, right) = title.split_once('-')?;
    let vol = left.trim();
    if !numlike(vol) {
        return None;
    }
    let right = right.trim_start();
    let mut it = right.splitn(2, char::is_whitespace);
    let num = it.next().unwrap_or("");
    if !numlike(num) {
        return None;
    }
    let name = it.next().unwrap_or("").trim().to_string();
    Some((vol.to_string(), num.to_string(), name))
}

/// JS-объект `window.__DATA__ = {…};` из HTML тайтла (до первого `};`).
fn extract_data_json(html: &str) -> Option<&str> {
    let after = &html[html.find("window.__DATA__")?..];
    let open = after.find('{')?;
    let end = after[open..].find("};")?;
    Some(&after[open..open + end + 1])
}

/// Карточки поиска `h3.readed__title a` в `#dle-content` -> SearchResult.
pub fn parse_search(html: &str, limit: usize) -> Vec<SearchResult> {
    let doc = Html::parse_document(html);
    let mut seen: HashSet<String> = HashSet::new();
    let mut out = Vec::new();
    for a in doc.select(&selector("#dle-content h3.readed__title a")) {
        let Some(href) = a.value().attr("href") else {
            continue;
        };
        let Some(seg) = story_seg(href) else {
            continue;
        };
        // Дедуп по news_id (карточка дублируется постером+заголовком).
        let Some(id) = news_id(seg) else { continue };
        if !seen.insert(id) {
            continue;
        }
        // Карточка даёт название как «Eng / Rus» одной строкой. Разбиваем на
        // основное + альтернативы, иначе агрегатор не склеит comx с другими
        // сайтами (нормализованная «one piece ван пис» != «ван пис»).
        let raw_title = a.text().collect::<String>();
        let parts: Vec<String> = raw_title
            .split('/')
            .map(|s| s.trim().to_string())
            .filter(|s| !s.is_empty())
            .collect();
        let (title, alt_titles) = match parts.split_first() {
            Some((first, rest)) => (first.clone(), rest.to_vec()),
            None => (href.to_string(), Vec::new()),
        };
        out.push(SearchResult {
            source_id: ID.into(),
            manga_id: seg.to_string(),
            title,
            alt_titles,
            url: absolutize(href),
            ..Default::default()
        });
        if out.len() >= limit {
            break;
        }
    }
    out
}

/// Список глав из `window.__DATA__` (сортировка по `posi`).
pub fn parse_chapters(html: &str) -> Result<Vec<ChapterInfo>, SourceError> {
    let json = extract_data_json(html)
        .ok_or_else(|| SourceError::Parse(NAME.into(), "window.__DATA__ не найден".into()))?;
    let v: Value =
        serde_json::from_str(json).map_err(|e| SourceError::Parse(NAME.into(), e.to_string()))?;
    let chapters = v
        .get("chapters")
        .and_then(Value::as_array)
        .cloned()
        .unwrap_or_default();
    let mut rows: Vec<(f64, ChapterInfo)> = chapters
        .iter()
        .filter_map(Value::as_object)
        .map(|ch| {
            let parsed = parse_title(&str_or_empty(ch.get("title")));
            let volume = parsed
                .as_ref()
                .map(|(v, _, _)| v.clone())
                .unwrap_or_default();
            let mut number = parsed
                .as_ref()
                .map(|(_, n, _)| n.clone())
                .unwrap_or_default();
            if number.is_empty() {
                number = py_str_or_empty(ch.get("number"));
                if number.is_empty() {
                    number = py_str_or_empty(ch.get("posi"));
                }
            }
            let name = parsed.map(|(_, _, nm)| nm).unwrap_or_default();
            let posi = ch.get("posi").and_then(Value::as_f64).unwrap_or(0.0);
            (
                posi,
                ChapterInfo {
                    chapter_id: py_str(ch.get("id")),
                    volume,
                    number,
                    name,
                    ..Default::default()
                },
            )
        })
        .collect();
    rows.sort_by(|a, b| a.0.partial_cmp(&b.0).unwrap_or(std::cmp::Ordering::Equal));
    Ok(rows.into_iter().map(|(_, c)| c).collect())
}

/// Ответ `chapters/download` -> нормализованный URL архива главы.
/// `success:false`/пустой `data` = скачивание только для авторизованных
/// (нужен логин на com-x.life) -> AuthRequired.
pub fn parse_download(raw: &str) -> Result<String, SourceError> {
    let v: Value =
        serde_json::from_str(raw).map_err(|e| SourceError::Parse(NAME.into(), e.to_string()))?;
    let data = v.get("data").and_then(Value::as_str).unwrap_or_default();
    if data.is_empty() || v.get("success").and_then(Value::as_bool) == Some(false) {
        return Err(SourceError::AuthRequired(NAME.into()));
    }
    // protocol-relative `//host/…` (+ возможные экранированные слэши) -> https.
    Ok(format!("https:{}", data.replace("\\/", "/")))
}

/// С 2026-11 анонимный запрос к com-x.life уводит редиректом на JS-заглушку
/// `/_c?t=…` (404). Обычным HTTP-клиентом она не проходится, нужна сессия из
/// окна входа: отдаём `AuthRequired` вместо «HTTP 404», который выглядел как
/// «страницы нет». Трекер S3 считает это сбоем цели, а не блоком сайта.
fn antibot_to_auth(e: SourceError) -> SourceError {
    match e {
        SourceError::Http(_, ref msg) if msg.contains("(редирект на /_c)") => {
            SourceError::AuthRequired(format!(
                "{NAME} (анти-бот-заглушка — войдите на сайт в окне входа)"
            ))
        }
        other => other,
    }
}

pub struct ComXSource {
    client: reqwest::Client,
    policy: http::RetryPolicy,
}

impl ComXSource {
    pub fn new(token: Option<String>) -> Self {
        Self {
            client: base_client(config::USER_AGENT, token.as_deref()),
            policy: http::RetryPolicy::default(),
        }
    }

    async fn get_text(&self, url: &str, query: &[(String, String)]) -> Result<String, SourceError> {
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
        .await
        .map_err(antibot_to_auth)?;
        let text = resp.text().await.map_err(|e| {
            SourceError::Http(NAME.into(), format!("запрос не удался: {url} :: {e}"))
        })?;
        // Cloudflare JS-challenge: reqwest его не решает — нужен свежий cookie.
        if text.contains("Just a moment") || text.contains("cf-challenge-running") {
            return Err(SourceError::Http(
                NAME.into(),
                "Cloudflare-челлендж: нужен свежий cookie (cf_clearance) из вебвью-захвата".into(),
            ));
        }
        crate::record::tap(url, &text);
        Ok(text)
    }
}

#[async_trait]
impl MangaSource for ComXSource {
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
        // Глава = ZIP-архив; download.rs распаковывает его. Реально работает
        // только под логином на com-x.life (иначе get_pages -> AuthRequired).
        true
    }
    fn status(&self) -> SourceStatus {
        SourceStatus::Unverified
    }

    async fn search(&self, query: &str, limit: usize) -> Result<Vec<SearchResult>, SourceError> {
        // Поиск path-based: /search/{query} с percent-энкодом сегмента.
        let mut url = reqwest::Url::parse(BASE_URL)
            .map_err(|e| SourceError::Http(NAME.into(), e.to_string()))?;
        url.path_segments_mut()
            .map_err(|_| SourceError::Http(NAME.into(), "base_url без пути".into()))?
            .extend(["search", query]);
        let raw = self.get_text(url.as_str(), &[]).await?;
        Ok(parse_search(&raw, limit))
    }

    async fn get_chapters(&self, manga_id: &str) -> Result<Vec<ChapterInfo>, SourceError> {
        // manga_id = сегмент URL тайтла `12345-slug.html`; список глав — в
        // window.__DATA__ на самой странице тайтла.
        let raw = self
            .get_text(&format!("{BASE_URL}/{manga_id}"), &[])
            .await?;
        parse_chapters(&raw)
    }

    async fn get_pages(
        &self,
        manga_id: &str,
        chapter: &ChapterInfo,
    ) -> Result<Vec<PageInfo>, SourceError> {
        // Глава отдаётся одним архивом (POST chapters/download). Возвращаем одну
        // PageInfo с URL архива — download.rs распакует ZIP в страницы 001..N.
        let nid = news_id(manga_id)
            .ok_or_else(|| SourceError::Parse(NAME.into(), format!("news_id из {manga_id}")))?;
        let referer = format!("{BASE_URL}/{manga_id}");
        let resp = self
            .client
            .post(format!(
                "{BASE_URL}/engine/ajax/controller.php?mod=api&action=chapters/download"
            ))
            .header("X-Requested-With", "XMLHttpRequest")
            .header("Origin", BASE_URL)
            .header("Referer", &referer)
            .header(
                "Content-Type",
                "application/x-www-form-urlencoded; charset=UTF-8",
            )
            // chapter_id/news_id — числовые DLE-id, спецсимволов нет (энкод не нужен).
            .body(format!("chapter_id={}&news_id={nid}", chapter.chapter_id))
            .send()
            .await
            .map_err(|e| SourceError::Http(NAME.into(), format!("download-ajax :: {e}")))?;
        let raw = resp
            .text()
            .await
            .map_err(|e| SourceError::Http(NAME.into(), e.to_string()))?;
        let url = parse_download(&raw)?;
        // Скачивание архива требует тех же кук и Referer на страницу тайтла.
        Ok(vec![PageInfo {
            index: 1,
            url,
            headers: HashMap::from([("Referer".to_string(), referer)]),
            ..Default::default()
        }])
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn antibot_redirect_becomes_auth_required() {
        let e = antibot_to_auth(SourceError::Http(
            "https://com-x.life/search/x".into(),
            "HTTP 404 (редирект на /_c)".into(),
        ));
        assert!(matches!(e, SourceError::AuthRequired(ref m) if m.contains("окне входа")));
        // Обычный 404 остаётся как есть.
        let e = antibot_to_auth(SourceError::Http("u".into(), "HTTP 404".into()));
        assert!(matches!(e, SourceError::Http(_, ref m) if m == "HTTP 404"));
    }

    #[test]
    fn search_extracts_story_path_title_url_dedup() {
        let html = r#"<div id="dle-content">
            <div class="readed"><h3 class="readed__title"><a href="/12345-berserk.html">Берсерк</a></h3></div>
            <div class="readed"><h3 class="readed__title"><a href="https://com-x.life/12345-berserk.html">дубль</a></h3></div>
            <div class="readed"><h3 class="readed__title"><a href="/678-spawn.html">Спаун</a></h3></div>
        </div>
        <h3 class="readed__title"><a href="/999-outside.html">вне dle-content</a></h3>"#;
        let out = parse_search(html, 10);
        assert_eq!(out.len(), 2);
        // manga_id = сегмент URL тайтла (для get_chapters по URL); news_id из него.
        assert_eq!(out[0].manga_id, "12345-berserk.html");
        assert_eq!(news_id(&out[0].manga_id).as_deref(), Some("12345"));
        assert_eq!(out[0].title, "Берсерк");
        assert_eq!(out[0].url, "https://com-x.life/12345-berserk.html");
        assert_eq!(out[1].manga_id, "678-spawn.html");
    }

    #[test]
    fn search_splits_eng_rus_title_into_alts() {
        // Реальный формат карточки comx: «Eng / Rus» -> title + alt (для склейки
        // с группами агрегатора по нормализованному названию).
        let html = r#"<div id="dle-content">
            <div class="readed"><h3 class="readed__title"><a href="/2789-berserk.html">One Piece / Ван Пис</a></h3></div>
        </div>"#;
        let out = parse_search(html, 10);
        assert_eq!(out.len(), 1);
        assert_eq!(out[0].title, "One Piece");
        assert_eq!(out[0].alt_titles, vec!["Ван Пис".to_string()]);
    }

    #[test]
    fn chapters_parse_title_and_sort_by_posi() {
        // Первый формат "vol - ch name", второй — только posi/number; порядок по posi.
        let html = r#"<script>window.__DATA__ = {"title":"Berserk","chapters":[
            {"id":20,"title":"1 - 5 Пролог","posi":2},
            {"id":10,"title":"без формата","number":1,"posi":1}
        ]};</script>"#;
        let ch = parse_chapters(html).expect("разобрано");
        assert_eq!(ch.len(), 2);
        // posi=1 первым.
        assert_eq!(ch[0].chapter_id, "10");
        assert_eq!(ch[0].number, "1"); // fallback на number
        assert_eq!(ch[0].volume, "");
        assert_eq!(ch[1].chapter_id, "20");
        assert_eq!((ch[1].volume.as_str(), ch[1].number.as_str()), ("1", "5"));
        assert_eq!(ch[1].name, "Пролог");
    }

    #[test]
    fn download_normalizes_url_and_auth_on_empty() {
        let ok = r#"{"data":"//static.com-x.life\/archives\/a.zip","success":true}"#;
        assert_eq!(
            parse_download(ok).expect("url"),
            "https://static.com-x.life/archives/a.zip"
        );
        // Скачивание только для авторизованных: success:false / пустой data.
        let auth = r#"{"data":"","success":false}"#;
        assert!(matches!(
            parse_download(auth),
            Err(SourceError::AuthRequired(_))
        ));
    }
}
