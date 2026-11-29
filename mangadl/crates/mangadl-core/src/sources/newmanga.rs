//! Адаптер newmanga.org (Zenmanga) — детали: docs/SITES.md и
//! docs/ARCHITECTURE.md («Headless-мост»); API снят live 2026-07-20 из бандлов фронта
//! (`src/api/v3/client.ts`, `src/store/reader`) и подтверждён живыми запросами.
//! Всё same-origin (поддомены neo/api без публичного DNS). Авторизация —
//! HTTP **Basic** (логин:пароль), не JWT.
//!
//! Поток: search — скрейп фронт-каталога `/titles?query=` через headless-мост
//! (API-поиск v3 закрыт SmartCaptcha: фронт шлёт `X-Captcha-Token`, сырому
//! запросу его взять неоткуда; браузерная страница разруливает капчу сама) ->
//! ветки из /api/v2/projects/{slug} -> главы GET /api/v2/branches/{id}/chapters
//! постранично (v3 `chapters/all` НЕ использовать: отдаёт устаревший спарсенный
//! набор без перезалитых глав — у них новые id и только у них живые страницы)
//! -> страницы GET /api/v3/chapters/{id}/pages: `origin` +
//! `pages[].slices[].path`, картинка = /storage/origin_proxy/{origin}/{ch}/{path}
//! (или /api/v3/chapters/{ch}/pages/{index}/{path} при origin=="api").
//! Главы/страницы ходят обычным reqwest — мост нужен только поиску.

use std::collections::HashSet;
use std::sync::Arc;

use async_trait::async_trait;
use base64::Engine;
use scraper::{Html, Selector};
use serde_json::Value;

use crate::bridge::{self, headless_required, BridgeRequest, HeadlessBridge};
use crate::config;
use crate::error::SourceError;
use crate::http;
use crate::source::{ChapterInfo, MangaSource, PageInfo, SearchResult, SourceStatus};

use super::{base_client, py_str, py_str_or_empty, referer_headers, str_or_empty};

const API: &str = "https://newmanga.org/api/v2";
const API_V3: &str = "https://newmanga.org/api/v3";
/// Навигация моста: загрузка SPA + SmartCaptcha-шилд + рендер карточек.
const SEARCH_TIMEOUT_MS: u64 = 30_000;
/// Карточки результатов отрисованы: ссылки на тайтлы `/p/<slug>`.
const SEARCH_READY_SELECTOR: &str = r#"a[href^="/p/"]"#;

pub const ID: &str = "newmanga";
pub const NAME: &str = "NewManga";
pub const BASE_URL: &str = "https://newmanga.org";
pub const NOTES: &str =
    "API same-origin /api/v2+v3; поиск через headless-мост (GUI); токен = «логин:пароль» (Basic).";

/// Размер страницы списка глав (как count=100 у remanga — меньше запросов).
pub const CHAPTERS_PAGE_SIZE: usize = 100;
/// Страховка от бесконечной пагинации, если сервер игнорирует `page`
/// (см. webtoons::MAX_LIST_PAGES).
const MAX_CHAPTER_PAGES: u32 = 300;

fn parse_json(raw: &str) -> Result<Value, SourceError> {
    serde_json::from_str(raw).map_err(|e| SourceError::Parse(NAME.into(), e.to_string()))
}

/// Разбор отрисованного фронт-каталога `/titles?query=`: карточки — ссылки
/// `<a href="/p/<slug>" title="Название">` (Vuetify, live 2026-07-20).
/// Название из атрибута `title`; фолбэк — текст ссылки, затем slug.
pub fn parse_search_html(html: &str, limit: usize) -> Vec<SearchResult> {
    let doc = Html::parse_document(html);
    let sel = Selector::parse(SEARCH_READY_SELECTOR).expect("валидный CSS-селектор");
    let mut seen: HashSet<String> = HashSet::new();
    let mut out = Vec::new();
    for a in doc.select(&sel) {
        let Some(href) = a.value().attr("href") else {
            continue;
        };
        let slug = &href["/p/".len()..];
        if slug.is_empty() || slug.contains('/') || !seen.insert(slug.to_string()) {
            continue;
        }
        let title = a
            .value()
            .attr("title")
            .map(str::trim)
            .filter(|t| !t.is_empty())
            .map(str::to_string)
            .or_else(|| {
                a.text()
                    .map(str::trim)
                    .find(|t| t.chars().count() >= 2)
                    .map(str::to_string)
            })
            .unwrap_or_else(|| slug.to_string());
        out.push(SearchResult {
            source_id: ID.into(),
            manga_id: slug.to_string(),
            title,
            url: format!("{BASE_URL}/p/{slug}"),
            ..Default::default()
        });
        if out.len() >= limit {
            break;
        }
    }
    out
}

/// Ветки перевода из /v2/projects/{slug}: (branch_id, команда через запятую).
pub fn parse_branches(raw: &str) -> Result<Vec<(i64, String)>, SourceError> {
    let v = parse_json(raw)?;
    // Ответ — объект проекта; branches на верхнем уровне (или под result).
    let branches = v
        .get("branches")
        .or_else(|| v.pointer("/result/branches"))
        .and_then(Value::as_array)
        .cloned()
        .unwrap_or_default();
    let mut out = Vec::new();
    for br in &branches {
        let Some(bid) = br.get("id").and_then(Value::as_i64) else {
            continue;
        };
        let team = br
            .get("translators")
            .and_then(Value::as_array)
            .map(|arr| {
                arr.iter()
                    .filter_map(|t| {
                        t.as_str()
                            .map(str::to_string)
                            .or_else(|| t.get("name").and_then(Value::as_str).map(str::to_string))
                            .or_else(|| {
                                t.pointer("/team/name")
                                    .and_then(Value::as_str)
                                    .map(str::to_string)
                            })
                    })
                    .filter(|s| !s.is_empty())
                    .collect::<Vec<_>>()
                    .join(", ")
            })
            .unwrap_or_default();
        out.push((bid, team));
    }
    Ok(out)
}

/// Список глав ветки. Live 2026-07-20: /api/v3/branches/{id}/chapters/all
/// отдаёт голый массив; терпимо поддержаны и обёртки `{items}`/`{chapters}`.
pub fn parse_chapters_page(
    raw: &str,
    team: &str,
    branch_id: i64,
) -> Result<Vec<ChapterInfo>, SourceError> {
    let v = parse_json(raw)?;
    let items = v
        .as_array()
        .cloned()
        .or_else(|| v.get("items").and_then(Value::as_array).cloned())
        .or_else(|| v.get("chapters").and_then(Value::as_array).cloned())
        .unwrap_or_default();
    Ok(items
        .iter()
        .filter_map(Value::as_object)
        .map(|ch| {
            // team главы приоритетнее (translator), иначе — команда ветки.
            let ch_team = str_or_empty(ch.get("translator"));
            ChapterInfo {
                chapter_id: py_str(ch.get("id")),
                volume: py_str_or_empty(ch.get("tom")),
                number: py_str_or_empty(ch.get("number")),
                name: str_or_empty(ch.get("name")).trim().to_string(),
                team: if ch_team.is_empty() {
                    team.to_string()
                } else {
                    ch_team
                },
                branch_id: Some(branch_id.to_string()),
                paid: false,
            }
        })
        .collect())
}

/// Страницы главы из GET /api/v3/chapters/{id}/pages (форма снята из
/// `src/store/reader` фронта): `{origin, pages:[{index, slices:[{path,format}]}]}`.
/// Правило URL — из геттера `url()` компонента страницы читалки:
/// origin=="api" -> /api/v3/chapters/{ch}/pages/{index}/{path},
/// иначе -> /storage/origin_proxy/{origin}/{ch}/{path}.
/// Слайс (полоска высокой страницы) считается отдельной страницей — нумерация
/// сквозная, сшивка не нужна для чтения.
pub fn parse_pages(raw: &str, chapter_id: &str) -> Result<Vec<PageInfo>, SourceError> {
    let v = parse_json(raw)?;
    let origin = str_or_empty(v.get("origin"));
    let pages = v
        .get("pages")
        .and_then(Value::as_array)
        .cloned()
        .unwrap_or_default();
    let mut out: Vec<PageInfo> = Vec::new();
    for p in &pages {
        let index = p
            .get("index")
            .and_then(Value::as_u64)
            .unwrap_or(out.len() as u64 + 1);
        let slices = p.get("slices").and_then(Value::as_array);
        for slice in slices.map(Vec::as_slice).unwrap_or_default() {
            let Some(path) = slice
                .get("path")
                .and_then(Value::as_str)
                .filter(|s| !s.is_empty())
            else {
                continue;
            };
            let url = if origin == "api" {
                format!("{API_V3}/chapters/{chapter_id}/pages/{index}/{path}")
            } else {
                format!("{BASE_URL}/storage/origin_proxy/{origin}/{chapter_id}/{path}")
            };
            out.push(PageInfo {
                index: out.len() as u32 + 1,
                url,
                headers: referer_headers(BASE_URL),
            });
        }
    }
    Ok(out)
}

/// Авторизация newmanga — HTTP Basic: в tokens.json лежит «логин:пароль»
/// (кодируем в `Basic base64` сами) или уже готовое «Basic …». Пароль не
/// логируем и не хардкодим.
pub fn to_basic_auth(token: Option<&str>) -> Option<String> {
    let t = token?.trim();
    if t.is_empty() {
        return None;
    }
    let lower = t.to_lowercase();
    if lower.starts_with("basic ") || lower.starts_with("bearer ") || lower.starts_with("cookie:") {
        return Some(t.to_string());
    }
    if t.contains(':') {
        let b64 = base64::engine::general_purpose::STANDARD.encode(t);
        return Some(format!("Basic {b64}"));
    }
    Some(t.to_string()) // неизвестный формат — как есть (base_client разрулит)
}

pub struct NewMangaSource {
    client: reqwest::Client,
    policy: http::RetryPolicy,
    bridge: Option<Arc<dyn HeadlessBridge>>,
}

impl NewMangaSource {
    pub fn new(token: Option<String>) -> Self {
        let auth = to_basic_auth(token.as_deref());
        Self {
            client: base_client(config::USER_AGENT, auth.as_deref()),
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
impl MangaSource for NewMangaSource {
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
        // API-поиск (POST /api/v3/search) закрыт DDoS-Guard + SmartCaptcha
        // (X-Captcha-Token) — скрейпим фронт-каталог: страница сама проходит
        // защиту, мост забирает отрисованные карточки.
        let Some(bridge) = &self.bridge else {
            return Err(headless_required(NAME, "поиск закрыт DDoS-Guard/капчой"));
        };
        let url = reqwest::Url::parse_with_params(
            &format!("{BASE_URL}/titles"),
            [("query", query)].iter().filter(|(_, v)| !v.is_empty()),
        )
        .map_err(|e| SourceError::Parse(NAME.into(), format!("плохой URL поиска: {e}")))?;
        let html = bridge
            .run(BridgeRequest {
                url: url.to_string(),
                wait_selector: Some(SEARCH_READY_SELECTOR.into()),
                fetch: None,
                timeout_ms: SEARCH_TIMEOUT_MS,
            })
            .await?;
        crate::record::tap(url.as_str(), &html);
        let out = parse_search_html(&html, limit);
        if out.is_empty() {
            // Селектор мог не дождаться из-за антибота — мост отдаёт что успело
            // отрисоваться (заглушку DDoS-Guard/капчу). Не выдаём её за
            // «ничего не найдено»; честный пустой поиск остаётся Ok([]).
            let l = html.to_lowercase();
            if l.contains("ddos-guard") || l.contains("captcha") {
                return Err(SourceError::Parse(
                    NAME.into(),
                    "антибот не пройден (DDoS-Guard/капча) — повторите поиск".into(),
                ));
            }
        }
        Ok(out)
    }

    async fn get_chapters(&self, manga_id: &str) -> Result<Vec<ChapterInfo>, SourceError> {
        let raw = self
            .get_text(&format!("{API}/projects/{manga_id}"), &[])
            .await?;
        let mut out = Vec::new();
        for (bid, team) in parse_branches(&raw)? {
            // Именно v2 постранично — этим же живёт страница тайтла сайта.
            // v3 chapters/all выглядит удобнее (один запрос), но отдаёт
            // устаревший набор: перезалитые главы там под старыми мёртвыми id.
            let mut page: u32 = 1;
            while page <= MAX_CHAPTER_PAGES {
                let q = vec![
                    ("page".to_string(), page.to_string()),
                    ("size".to_string(), CHAPTERS_PAGE_SIZE.to_string()),
                    ("reverse".to_string(), "false".to_string()),
                ];
                let raw = self
                    .get_text(&format!("{API}/branches/{bid}/chapters"), &q)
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
        let url = format!("{API_V3}/chapters/{}/pages", chapter.chapter_id);
        // Не get_text: 404 "data-not-found" — легитимное состояние (глава
        // истекла/платная/изъята), его надо отличать от сетевых ошибок.
        let resp = self.client.get(&url).send().await.map_err(|e| {
            SourceError::Http(NAME.into(), format!("запрос не удался: {url} :: {e}"))
        })?;
        let status = resp.status();
        let text = resp
            .text()
            .await
            .map_err(|e| SourceError::Http(NAME.into(), format!("{url} :: {e}")))?;
        crate::record::tap(&url, &text);
        if status.as_u16() == 404 && text.contains("data-not-found") {
            // Пусто -> общий предохранитель пайплайна посчитает «скрыта/недоступна».
            return Ok(Vec::new());
        }
        if !status.is_success() {
            return Err(SourceError::Http(
                NAME.into(),
                format!("HTTP {} :: {url}", status.as_u16()),
            ));
        }
        parse_pages(&text, &chapter.chapter_id)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn search_html_extracts_slug_title_dedup_and_limit() {
        // Vuetify-карточки фронт-каталога (live 2026-07-20): title-атрибут ссылки.
        let html = r#"<div>
            <a href="/p/berserk-of-gluttony" class="v-card" title="Ненасытный Берсерк"><div>…</div></a>
            <a href="/p/berserk-of-gluttony" title="дубль"></a>
            <a href="/p/no-title-attr"><div class="t">Текстом</div></a>
            <a href="/p/bare"></a>
            <a href="/p/x/edit" title="подстраница"></a>
            <a href="/p/over-limit" title="лишний"></a>
        </div>"#;
        let out = parse_search_html(html, 3);
        assert_eq!(out.len(), 3);
        assert_eq!(out[0].manga_id, "berserk-of-gluttony");
        assert_eq!(out[0].title, "Ненасытный Берсерк");
        assert_eq!(out[0].url, "https://newmanga.org/p/berserk-of-gluttony");
        assert_eq!(out[1].title, "Текстом"); // фолбэк: текст ссылки
        assert_eq!(out[2].title, "bare"); // фолбэк: slug
    }

    #[test]
    fn branches_extract_id_and_team() {
        let raw = r#"{"slug":"berserk","branches":[
            {"id":55,"translators":[{"name":"Team X"},{"name":"Team Y"}]},
            {"id":56,"translators":["Solo"]},
            {"id":57}
        ]}"#;
        let br = parse_branches(raw).expect("разобрано");
        assert_eq!(
            br,
            vec![
                (55, "Team X, Team Y".to_string()),
                (56, "Solo".to_string()),
                (57, String::new()),
            ]
        );
    }

    #[test]
    fn chapters_map_tom_number_branch_and_team() {
        let raw = r#"{"chapters":[
            {"id":987654,"tom":1,"number":3,"name":" Глава 3 ","translator":"Team X"},
            {"id":987655,"tom":1,"number":3.5,"name":null}
        ],"count":2}"#;
        let ch = parse_chapters_page(raw, "Ветка", 55).expect("разобрано");
        assert_eq!(ch.len(), 2);
        assert_eq!(ch[0].chapter_id, "987654");
        assert_eq!((ch[0].volume.as_str(), ch[0].number.as_str()), ("1", "3"));
        assert_eq!(ch[0].name, "Глава 3");
        assert_eq!(ch[0].team, "Team X"); // translator главы приоритетнее
        assert_eq!(ch[0].branch_id, Some("55".to_string()));
        assert_eq!(ch[1].number, "3.5"); // дробный номер
        assert_eq!(ch[1].team, "Ветка"); // fallback на команду ветки
        assert_eq!(ch[1].name, "");
    }

    #[test]
    fn pages_build_origin_proxy_and_api_urls() {
        // Живая форма /api/v3/chapters/{id}/pages (naruto, глава 109263).
        let raw = r#"{"is_static":true,"origin":"app_disk2_main","pages":[
            {"index":1,"slices":[{"format":"webp","path":"1_aaa.webp","size":{"width":915,"height":1300}}]},
            {"index":2,"slices":[{"format":"webp","path":"2_b1.webp"},{"format":"webp","path":"2_b2.webp"}]},
            {"index":3,"slices":[]}
        ]}"#;
        let pages = parse_pages(raw, "109263").expect("разобрано");
        assert_eq!(pages.len(), 3); // 2 слайса второй страницы = 2 «страницы»
        assert_eq!(
            pages[0].url,
            "https://newmanga.org/storage/origin_proxy/app_disk2_main/109263/1_aaa.webp"
        );
        assert_eq!((pages[0].index, pages[1].index, pages[2].index), (1, 2, 3));
        assert!(pages[2].url.ends_with("/109263/2_b2.webp"));
        assert_eq!(pages[0].headers["Referer"], "https://newmanga.org/");
        // origin=="api" -> путь через сам api/v3.
        let raw_api = r#"{"origin":"api","pages":[{"index":7,"slices":[{"path":"x.webp"}]}]}"#;
        let p = parse_pages(raw_api, "42").expect("разобрано");
        assert_eq!(
            p[0].url,
            "https://newmanga.org/api/v3/chapters/42/pages/7/x.webp"
        );
        // Пусто -> пусто (предохранитель пайплайна посчитает недоступной).
        assert!(parse_pages(r#"{"origin":"x","pages":[]}"#, "1")
            .expect("пусто")
            .is_empty());
    }

    #[test]
    fn basic_auth_encodes_login_password() {
        // «логин:пароль» -> Basic base64; готовые формы — как есть.
        assert_eq!(
            to_basic_auth(Some("user:pass")).as_deref(),
            Some("Basic dXNlcjpwYXNz")
        );
        assert_eq!(
            to_basic_auth(Some("Basic dXNlcjpwYXNz")).as_deref(),
            Some("Basic dXNlcjpwYXNz")
        );
        assert_eq!(to_basic_auth(Some("  ")), None);
        assert_eq!(to_basic_auth(None), None);
        // JWT без двоеточия не трогаем (уйдёт как Bearer через base_client).
        assert_eq!(
            to_basic_auth(Some("eyJx.eyJy.zzz")).as_deref(),
            Some("eyJx.eyJy.zzz")
        );
    }

    #[test]
    fn chapters_page_supports_items_and_bare_array_shapes() {
        // Обёртка {items,count} (v2) и голый массив (v3 chapters/all).
        let raw = r#"{"items":[{"id":7,"tom":1,"number":1}],"count":1}"#;
        let ch = parse_chapters_page(raw, "", 9).expect("разобрано");
        assert_eq!(ch.len(), 1);
        assert_eq!(ch[0].chapter_id, "7");
        let raw = r#"[{"id":89754,"tom":0,"number":0.0,"translator":"Заливальщики Team"}]"#;
        let ch = parse_chapters_page(raw, "", 5314).expect("разобрано");
        assert_eq!(ch.len(), 1);
        assert_eq!(ch[0].chapter_id, "89754");
        assert_eq!(ch[0].team, "Заливальщики Team");
    }

    #[tokio::test]
    async fn search_without_bridge_gives_explicit_error() {
        // Без моста — прежняя внятная ошибка, без сети.
        let src = NewMangaSource::new(None).with_bridge(None);
        let err = src.search("berserk", 5).await.unwrap_err();
        assert!(matches!(err, SourceError::NotImplemented(..)));
        assert!(err.to_string().contains("браузер"), "{err}");
    }

    #[tokio::test]
    async fn search_via_bridge_scrapes_titles_page() {
        // Контракт адаптер<->мост: навигация на /titles?query=… (скрейп-режим,
        // ждём карточки), отрисованный HTML уходит в parse_search_html.
        struct FakeBridge(std::sync::Mutex<Option<BridgeRequest>>);
        #[async_trait]
        impl crate::bridge::HeadlessBridge for FakeBridge {
            async fn run(&self, req: BridgeRequest) -> Result<String, SourceError> {
                *self.0.lock().expect("mutex") = Some(req);
                Ok(r#"<a href="/p/berserk" title="Берсерк"></a>"#.into())
            }
        }
        let fake = Arc::new(FakeBridge(std::sync::Mutex::new(None)));
        let src = NewMangaSource::new(Some("user:pass".into())).with_bridge(Some(fake.clone()));
        let out = src.search("берсерк", 5).await.expect("поиск через мост");
        assert_eq!(out[0].manga_id, "berserk");
        assert_eq!(out[0].title, "Берсерк");
        let req = fake.0.lock().expect("mutex").take().expect("запрос дошёл");
        assert!(req.fetch.is_none(), "скрейп-режим, не fetch");
        assert_eq!(
            req.url,
            "https://newmanga.org/titles?query=%D0%B1%D0%B5%D1%80%D1%81%D0%B5%D1%80%D0%BA"
        );
        assert_eq!(req.wait_selector.as_deref(), Some(r#"a[href^="/p/"]"#));
    }
}
