//! Семейство *Lib (MangaLib/YaoiLib/HentaiLib) — порт
//! `mangalib_dl/sources/liblib.py` + нужного среза `api.py`/`models.py`.
//! Один API-хост `api.cdnlibs.org`, различие — site_id и домен читалки.
//! Чистые `parse_*` принимают сырой текст ответа — тестируются на фикстурах.

use std::time::Duration;

use async_trait::async_trait;
use serde_json::Value;
use tokio::sync::OnceCell;

use crate::config;
use crate::error::SourceError;
use crate::http;
use crate::source::{CatalogEntry, ChapterInfo, MangaSource, PageInfo, SearchResult};

/// Единый API для всего семейства.
pub const LIB_API_BASE: &str = "https://api.cdnlibs.org/api";

/// Запасные CDN картинок, если /constants недоступен (config.py 1:1).
pub const FALLBACK_IMAGE_SERVERS: [&str; 3] = [
    "https://img2.imglib.info",
    "https://img3.mixlib.me",
    "https://img4.imglib.info",
];

/// Метка для переводов без указанной команды (config.py UNSIGNED_LABEL).
pub const UNSIGNED_LABEL: &str = "Без указания команды";

/// Параметры конкретного сайта семейства (id/site_id/домен читалки).
pub struct LibSite {
    pub id: &'static str,
    pub name: &'static str,
    pub base_url: &'static str, // он же reader_url
    pub site_id: u32,
    pub can_download: bool,
    pub notes: &'static str,
    /// Сайт целиком 18+ (D14): при выключенном 18+ не опрашивается.
    pub adult: bool,
}

pub static MANGALIB: LibSite = LibSite {
    id: "mangalib",
    name: "MangaLib",
    base_url: "https://mangalib.me",
    site_id: 1,
    can_download: true,
    notes: "",
    adult: false,
};

pub static YAOILIB: LibSite = LibSite {
    id: "yaoilib",
    name: "YaoiLib / SlashLib",
    base_url: "https://v2.slashlib.me",
    site_id: 2,
    can_download: true,
    notes: "",
    adult: true,
};

pub static HENTAILIB: LibSite = LibSite {
    id: "hentailib",
    name: "HentaiLib",
    base_url: "https://hentailib.me",
    site_id: 4,
    can_download: true,
    notes: "18+: почти всё требует токен авторизации.",
    adult: true,
};

/// Метка 18+ тайтла: сайт целиком 18+ или `ageRestriction.id >= 4`
/// («18+»; у 0–3 метки до 16+). Нет поля — `None`.
fn lib_adult(it: &Value, site: &LibSite) -> Option<bool> {
    if site.adult {
        return Some(true);
    }
    it.get("ageRestriction")
        .and_then(|a| a.get("id"))
        .and_then(Value::as_u64)
        .map(|id| id >= 4)
}

use super::{py_str, str_or_empty};

/// Нормализация токена — порт из api.py: JWT не содержит пробелов, вычищаем
/// их (частая ошибка копирования), кроме одного после "Bearer".
pub fn normalize_token(token: &str) -> String {
    let t = token.trim();
    if t.to_lowercase().starts_with("bearer ") {
        format!("Bearer {}", t[7..].split_whitespace().collect::<String>())
    } else {
        format!("Bearer {}", t.split_whitespace().collect::<String>())
    }
}

/// Порт `MangaLibClient.build_image_url`.
pub fn build_image_url(server: &str, url_path: &str) -> String {
    format!(
        "{}/{}",
        server.trim_end_matches('/'),
        url_path.trim_start_matches('/')
    )
}

/// Порт `_is_future_iso` (publish_at в будущем = глава не вышла).
fn is_future_iso(v: Option<&Value>) -> bool {
    let Some(s) = v.and_then(Value::as_str).filter(|s| !s.is_empty()) else {
        return false;
    };
    chrono::DateTime::parse_from_rfc3339(&s.replace('Z', "+00:00"))
        .map(|dt| dt > chrono::Utc::now())
        .unwrap_or(false)
}

/// Разбор страницы каталога -> SearchResult'ы (порт `_LibSource.search`).
pub fn parse_search(
    raw: &str,
    site: &LibSite,
    limit: usize,
) -> Result<Vec<SearchResult>, SourceError> {
    let v: Value = serde_json::from_str(raw)
        .map_err(|e| SourceError::Parse(site.name.into(), e.to_string()))?;
    let items = v
        .get("data")
        .and_then(Value::as_array)
        .cloned()
        .unwrap_or_default();
    let mut out = Vec::new();
    for it in items.iter().take(limit) {
        let slug = [
            str_or_empty(it.get("slug_url")),
            str_or_empty(it.get("slug")),
        ]
        .into_iter()
        .find(|s| !s.is_empty())
        .unwrap_or_else(|| match it.get("id") {
            None => String::new(),
            some => py_str(some),
        });
        let alts: Vec<String> = [
            str_or_empty(it.get("name")),
            str_or_empty(it.get("eng_name")),
        ]
        .into_iter()
        .filter(|s| !s.is_empty())
        .collect();
        let cover = match it.get("cover") {
            Some(Value::Object(c)) => [c.get("default"), c.get("thumbnail")]
                .into_iter()
                .flatten()
                .filter_map(Value::as_str)
                .find(|s| !s.is_empty())
                .unwrap_or_default()
                .to_string(),
            _ => String::new(),
        };
        let title = [
            str_or_empty(it.get("rus_name")),
            str_or_empty(it.get("name")),
        ]
        .into_iter()
        .find(|s| !s.is_empty())
        .unwrap_or_else(|| slug.clone());
        out.push(SearchResult {
            source_id: site.id.into(),
            manga_id: slug.clone(),
            title,
            alt_titles: alts,
            url: format!("{}/ru/manga/{slug}", site.base_url),
            cover,
            chapters_count: None,
            extra: serde_json::json!({
                "items_count": it.get("items_count").cloned().unwrap_or(Value::Null)
            }),
            adult: lib_adult(it, site),
        });
    }
    Ok(out)
}

/// Размер страницы каталога *Lib (per_page в meta).
pub const CATALOG_PAGE_SIZE: usize = 60;

/// Разбор страницы каталога (sort_by=views: популярные — кандидаты топа;
/// sort_by=rate_avg отдаёт малоголосные «десятки») → записи + has_next_page.
pub fn parse_catalog(raw: &str, site: &LibSite) -> Result<(Vec<CatalogEntry>, bool), SourceError> {
    let v: Value = serde_json::from_str(raw)
        .map_err(|e| SourceError::Parse(site.name.into(), e.to_string()))?;
    let Some(items) = v.get("data").and_then(Value::as_array) else {
        return Err(SourceError::Parse(
            site.name.into(),
            "Неожиданный ответ каталога".into(),
        ));
    };
    let mut out = Vec::new();
    for it in items {
        let slug = [
            str_or_empty(it.get("slug_url")),
            str_or_empty(it.get("slug")),
        ]
        .into_iter()
        .find(|s| !s.is_empty())
        .unwrap_or_else(|| py_str(it.get("id")));
        if slug.is_empty() {
            continue;
        }
        let title = [
            str_or_empty(it.get("rus_name")),
            str_or_empty(it.get("name")),
        ]
        .into_iter()
        .find(|s| !s.is_empty())
        .unwrap_or_else(|| slug.clone());
        let alt_titles: Vec<String> = [
            str_or_empty(it.get("name")),
            str_or_empty(it.get("eng_name")),
        ]
        .into_iter()
        .filter(|s| !s.is_empty() && *s != title)
        .collect();
        let cover = match it.get("cover") {
            // Топу хватает превью — thumbnail предпочтительнее default.
            Some(Value::Object(c)) => [c.get("thumbnail"), c.get("default")]
                .into_iter()
                .flatten()
                .filter_map(Value::as_str)
                .find(|s| !s.is_empty())
                .unwrap_or_default()
                .to_string(),
            _ => String::new(),
        };
        let rating = it.get("rating");
        let average: f32 = rating
            .and_then(|r| r.get("average"))
            .map(|a| py_str(Some(a)))
            .and_then(|s| s.parse().ok())
            .unwrap_or(0.0);
        let votes = rating
            .and_then(|r| r.get("votes"))
            .and_then(Value::as_u64)
            .unwrap_or(0) as u32;
        out.push(CatalogEntry {
            source_id: site.id.into(),
            manga_id: slug.clone(),
            title,
            alt_titles,
            cover,
            url: format!("{}/ru/manga/{slug}", site.base_url),
            rating: average,
            rating_scale: 10.0,
            votes,
            adult: lib_adult(it, site),
        });
    }
    let has_next = v
        .get("meta")
        .and_then(|m| m.get("has_next_page"))
        .and_then(Value::as_bool)
        .unwrap_or(false);
    Ok((out, has_next))
}

/// Метка команды ветки — порт `Branch.team_label`.
fn team_label(teams: &[String]) -> String {
    let names: Vec<&str> = teams
        .iter()
        .map(String::as_str)
        .filter(|t| !t.is_empty())
        .collect();
    if names.is_empty() {
        UNSIGNED_LABEL.into()
    } else {
        names.join(", ")
    }
}

/// HentaiLib без действующего токена (нет или истёк) отвечает 404 на любую
/// главу, хотя поиск и список глав анонимны (SITES.md). Отдаём `AuthRequired`:
/// «HTTP 404» выглядел как сломанный адаптер.
fn chapter_404_to_auth(site: &LibSite, e: SourceError) -> SourceError {
    match e {
        SourceError::Http(_, ref msg) if site.id == "hentailib" && msg.starts_with("HTTP 404") => {
            SourceError::AuthRequired(format!(
                "{} (нужен действующий токен: без него главы отдают 404)",
                site.name
            ))
        }
        other => other,
    }
}

/// Разбор списка глав + разворот по веткам — порт `api.get_chapters`
/// (включая «грязные данные»: ветка/команда может быть строкой) +
/// `_LibSource.get_chapters` (одна ChapterInfo на ветку).
pub fn parse_chapters(raw: &str, site: &LibSite) -> Result<Vec<ChapterInfo>, SourceError> {
    let v: Value = serde_json::from_str(raw)
        .map_err(|e| SourceError::Parse(site.name.into(), e.to_string()))?;
    let Some(items) = v.get("data").and_then(Value::as_array) else {
        return Err(SourceError::Parse(
            site.name.into(),
            "Неожиданный ответ для глав".into(),
        ));
    };
    if items.is_empty() {
        // Порт LicensedTitleError: пустой список = лицензия/18+, нужен токен.
        return Err(SourceError::AuthRequired(site.name.into()));
    }
    let mut out = Vec::new();
    for it in items {
        let Some(obj) = it.as_object() else { continue };
        // Ветки: элемент может быть не-объектом — пропускаем; команда может
        // быть строкой вместо объекта (порт Chapter.from_api).
        let mut branches: Vec<(Option<i64>, Vec<String>)> = Vec::new();
        for b in obj
            .get("branches")
            .and_then(Value::as_array)
            .into_iter()
            .flatten()
        {
            let Some(bo) = b.as_object() else { continue };
            let teams: Vec<String> = bo
                .get("teams")
                .and_then(Value::as_array)
                .into_iter()
                .flatten()
                .filter_map(|t| match t {
                    Value::Object(to) => to.get("name").and_then(Value::as_str).map(str::to_string),
                    Value::String(s) => Some(s.clone()),
                    _ => None,
                })
                .filter(|name| !name.is_empty())
                .collect();
            branches.push((bo.get("branch_id").and_then(Value::as_i64), teams));
        }
        if branches.is_empty() {
            branches.push((None, Vec::new()));
        }
        let volume = py_str(obj.get("volume"));
        let number = py_str(obj.get("number"));
        let name = str_or_empty(obj.get("name")).trim().to_string();
        for (branch_id, teams) in branches {
            out.push(ChapterInfo {
                chapter_id: format!("{volume}/{number}"),
                volume: volume.clone(),
                number: number.clone(),
                name: name.clone(),
                team: team_label(&teams),
                branch_id: branch_id.map(|b| b.to_string()),
                paid: false, // ponytail: *Lib платность не отдаёт в списке — всплывёт Locked при скачке
            });
        }
    }
    Ok(out)
}

/// Страница главы *Lib: относительный путь на CDN.
#[derive(Debug)]
pub struct LibPage {
    pub index: u32,
    pub url_path: String,
}

/// Разбор деталей главы -> страницы; пустой список объясняем причиной —
/// порт `api.get_pages` (Unreleased/Locked/«нет страниц»).
pub fn parse_chapter_pages(raw: &str, site: &LibSite) -> Result<Vec<LibPage>, SourceError> {
    let v: Value = serde_json::from_str(raw)
        .map_err(|e| SourceError::Parse(site.name.into(), e.to_string()))?;
    let d = v
        .get("data")
        .cloned()
        .unwrap_or_else(|| serde_json::json!({}));
    let pages_raw = d
        .get("pages")
        .and_then(Value::as_array)
        .cloned()
        .unwrap_or_default();
    let pages: Vec<LibPage> = pages_raw
        .iter()
        .enumerate()
        .map(|(i, p)| LibPage {
            index: (i + 1) as u32,
            url_path: str_or_empty(p.get("url")),
        })
        .collect();
    if !pages.is_empty() {
        return Ok(pages);
    }

    // Страниц нет — выясняем причину для понятного сообщения.
    if is_future_iso(d.get("publish_at")) {
        return Err(SourceError::Unreleased(site.name.into()));
    }
    let rv = d.get("restricted_view");
    let is_locked = d.get("expired_type").and_then(Value::as_i64) == Some(1)
        || rv
            .and_then(Value::as_object)
            .map(|o| !o.get("is_open").and_then(Value::as_bool).unwrap_or(true))
            .unwrap_or(false);
    if is_locked {
        return Err(SourceError::Locked(site.name.into()));
    }
    Err(SourceError::Parse(
        site.name.into(),
        "В главе нет страниц (возможно, требуется токен)".into(),
    ))
}

/// Разбор /constants -> CDN-серверы данного site_id (порт `get_image_servers`,
/// без фолбэков — их добавляет вызывающий).
pub fn parse_image_servers(raw: &str, site_id: u32) -> Vec<String> {
    let Ok(v) = serde_json::from_str::<Value>(raw) else {
        return Vec::new();
    };
    let mut servers: Vec<String> = Vec::new();
    for s in v["data"]["imageServers"].as_array().into_iter().flatten() {
        let ids = s
            .get("site_ids")
            .and_then(Value::as_array)
            .cloned()
            .unwrap_or_default();
        if !ids.iter().any(|i| i.as_u64() == Some(site_id as u64)) {
            continue;
        }
        let url = str_or_empty(s.get("url")).trim_end_matches('/').to_string();
        if !url.is_empty() && !servers.contains(&url) {
            servers.push(url);
        }
    }
    servers
}

pub struct LibSource {
    site: &'static LibSite,
    client: reqwest::Client,
    limiter: http::Limiter,
    policy: http::RetryPolicy,
    image_servers: OnceCell<Vec<String>>,
    working_server: OnceCell<String>,
}

impl LibSource {
    pub fn new(site: &'static LibSite, token: Option<String>) -> Self {
        // Порт config.DEFAULT_HEADERS + Site-Id (+ нормализованный токен).
        let mut headers = reqwest::header::HeaderMap::new();
        let insert = |h: &mut reqwest::header::HeaderMap, k: &'static str, v: String| {
            if let Ok(val) = reqwest::header::HeaderValue::from_str(&v) {
                h.insert(k, val);
            }
        };
        insert(
            &mut headers,
            "accept",
            "application/json, text/plain, */*".into(),
        );
        insert(&mut headers, "referer", "https://mangalib.me/".into());
        insert(&mut headers, "origin", "https://mangalib.me".into());
        insert(&mut headers, "site-id", site.site_id.to_string());
        if let Some(t) = token {
            insert(&mut headers, "authorization", normalize_token(&t));
        }
        let client = http::client_builder()
            .user_agent(config::USER_AGENT)
            .timeout(Duration::from_secs_f64(config::REQUEST_TIMEOUT_SECS))
            .default_headers(headers)
            .build()
            .expect("reqwest-клиент собирается");
        Self {
            site,
            client,
            limiter: http::rate_limiter(config::API_RATE_RPS),
            policy: http::RetryPolicy::default(),
            image_servers: OnceCell::new(),
            working_server: OnceCell::new(),
        }
    }

    /// Рабочий CDN-сервер (кэшируется на время жизни источника). «main» из
    /// /constants бывает мёртв (img2.imglib.info -> 404 при живых картинках на
    /// img3.cdnlibs.org), поэтому пробуем серверы по образцу пути первой страницы
    /// (Range: 0-0) и берём первый отвечающий 2xx; иначе — первый по списку, но
    /// БЕЗ кэша: сбой всех проб (сеть/429/5xx) не должен залипнуть на всю загрузку.
    async fn working_server(&self, sample_path: &str) -> String {
        let servers = self.image_servers().await;
        let default = servers.first().cloned().unwrap_or_default();
        if sample_path.is_empty() || servers.len() < 2 {
            return default;
        }
        self.working_server
            .get_or_try_init(|| async {
                for s in servers {
                    let url = build_image_url(s, sample_path);
                    let ok = self
                        .client
                        .get(&url)
                        .header(reqwest::header::RANGE, "bytes=0-0")
                        .send()
                        .await
                        .map(|r| r.status().is_success())
                        .unwrap_or(false);
                    if ok {
                        return Ok(s.clone());
                    }
                }
                Err(())
            })
            .await
            .cloned()
            .unwrap_or(default)
    }

    async fn get_text(&self, url: &str, query: &[(String, String)]) -> Result<String, SourceError> {
        let resp = http::request_with_retries(
            &self.client,
            reqwest::Method::GET,
            url,
            Some(query),
            None,
            Some(&self.limiter),
            &self.policy,
        )
        .await?;
        let text = resp
            .text()
            .await
            .map_err(|e| SourceError::Http(url.into(), format!("Запрос не удался :: {e}")))?;
        crate::record::tap(url, &text);
        Ok(text)
    }

    async fn image_servers(&self) -> &[String] {
        self.image_servers
            .get_or_init(|| async {
                // Ошибка /constants не фатальна — остаёмся на фолбэках.
                let mut servers = match self
                    .get_text(
                        &format!("{LIB_API_BASE}/constants"),
                        &[("fields[]".into(), "imageServers".into())],
                    )
                    .await
                {
                    Ok(raw) => parse_image_servers(&raw, self.site.site_id),
                    Err(_) => Vec::new(),
                };
                for fb in FALLBACK_IMAGE_SERVERS {
                    if !servers.iter().any(|s| s == fb) {
                        servers.push(fb.to_string());
                    }
                }
                servers
            })
            .await
    }
}

#[async_trait]
impl MangaSource for LibSource {
    fn id(&self) -> &'static str {
        self.site.id
    }
    fn name(&self) -> &'static str {
        self.site.name
    }
    fn base_url(&self) -> &'static str {
        self.site.base_url
    }
    fn can_download(&self) -> bool {
        self.site.can_download
    }

    async fn search(&self, query: &str, limit: usize) -> Result<Vec<SearchResult>, SourceError> {
        let q: Vec<(String, String)> = vec![
            ("site_id[]".into(), self.site.site_id.to_string()),
            ("page".into(), "1".into()),
            ("fields[]".into(), "rate_avg".into()),
            ("fields[]".into(), "rate".into()),
            ("fields[]".into(), "releaseDate".into()),
            ("q".into(), query.into()),
        ];
        let raw = self.get_text(&format!("{LIB_API_BASE}/manga"), &q).await?;
        parse_search(&raw, self.site, limit)
    }

    async fn get_chapters(&self, manga_id: &str) -> Result<Vec<ChapterInfo>, SourceError> {
        let raw = self
            .get_text(&format!("{LIB_API_BASE}/manga/{manga_id}/chapters"), &[])
            .await?;
        parse_chapters(&raw, self.site)
    }

    async fn get_pages(
        &self,
        manga_id: &str,
        chapter: &ChapterInfo,
    ) -> Result<Vec<PageInfo>, SourceError> {
        let mut q: Vec<(String, String)> = vec![
            ("number".into(), chapter.number.clone()),
            ("volume".into(), chapter.volume.clone()),
        ];
        if let Some(bid) = chapter.branch_id.as_deref().filter(|b| !b.is_empty()) {
            let bid: i64 = bid.parse().map_err(|_| {
                SourceError::Parse(self.site.name.into(), format!("branch_id не число: {bid}"))
            })?;
            q.push(("branch_id".into(), bid.to_string()));
        }
        let raw = self
            .get_text(&format!("{LIB_API_BASE}/manga/{manga_id}/chapter"), &q)
            .await
            .map_err(|e| chapter_404_to_auth(self.site, e))?;
        let pages = parse_chapter_pages(&raw, self.site)?;
        let sample = pages
            .first()
            .map(|p| p.url_path.clone())
            .unwrap_or_default();
        let server = self.working_server(&sample).await;
        // CDN картинок *Lib отдаёт 403 без Referer на домен-читалку (хотлинк-защита).
        let headers = super::referer_headers(self.site.base_url);
        Ok(pages
            .into_iter()
            .map(|p| PageInfo {
                index: p.index,
                url: build_image_url(&server, &p.url_path),
                headers: headers.clone(),
                ..Default::default()
            })
            .collect())
    }

    async fn catalog_top(&self, limit: usize) -> Result<Vec<CatalogEntry>, SourceError> {
        let mut out = Vec::new();
        let mut page = 1u32;
        while out.len() < limit {
            let q: Vec<(String, String)> = vec![
                ("site_id[]".into(), self.site.site_id.to_string()),
                ("page".into(), page.to_string()),
                ("sort_by".into(), "views".into()),
                ("sort_type".into(), "desc".into()),
                ("fields[]".into(), "rate_avg".into()),
                ("fields[]".into(), "rate".into()),
            ];
            let raw = self.get_text(&format!("{LIB_API_BASE}/manga"), &q).await?;
            let (chunk, has_next) = parse_catalog(&raw, self.site)?;
            if chunk.is_empty() {
                break;
            }
            out.extend(chunk);
            if !has_next {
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
    fn token_is_normalized_like_python() {
        assert_eq!(normalize_token("  abc def "), "Bearer abcdef");
        assert_eq!(normalize_token("Bearer  x y\nz"), "Bearer xyz");
        assert_eq!(normalize_token("bearer tok"), "Bearer tok");
    }

    #[test]
    fn image_url_joins_slashes() {
        assert_eq!(
            build_image_url("https://img.example/", "//manga/a/1.jpg"),
            "https://img.example/manga/a/1.jpg"
        );
    }

    #[test]
    fn future_publish_at_is_unreleased() {
        let future = (chrono::Utc::now() + chrono::Duration::days(1)).to_rfc3339();
        let raw = format!(r#"{{"data":{{"pages":[],"publish_at":"{future}"}}}}"#);
        let err = parse_chapter_pages(&raw, &MANGALIB).expect_err("не вышла");
        assert!(matches!(err, SourceError::Unreleased(_)));
    }

    #[test]
    fn restricted_view_is_locked() {
        let raw = r#"{"data":{"pages":[],"restricted_view":{"is_open":false,"price":5}}}"#;
        let err = parse_chapter_pages(raw, &MANGALIB).expect_err("платная");
        assert!(matches!(err, SourceError::Locked(_)));
    }

    #[test]
    fn hentailib_chapter_404_means_auth_required() {
        let e404 = || SourceError::Http("u".into(), "HTTP 404".into());
        let err = chapter_404_to_auth(&HENTAILIB, e404());
        assert!(matches!(err, SourceError::AuthRequired(ref m) if m.contains("токен")));
        // У mangalib 404 — настоящая «нет главы», не подменяем.
        assert!(matches!(
            chapter_404_to_auth(&MANGALIB, e404()),
            SourceError::Http(..)
        ));
        let e500 = SourceError::Http("u".into(), "HTTP 500".into());
        assert!(matches!(
            chapter_404_to_auth(&HENTAILIB, e500),
            SourceError::Http(..)
        ));
    }

    #[test]
    fn empty_chapters_means_auth_required() {
        let err = parse_chapters(r#"{"data":[]}"#, &MANGALIB).expect_err("лицензия/18+");
        assert!(matches!(err, SourceError::AuthRequired(_)));
    }

    #[test]
    fn dirty_branches_are_tolerated() {
        // Ветка-строка пропускается; команда-строка принимается;
        // глава без веток получает одну «безымянную» ветку.
        let raw = r#"{"data":[
            {"volume":"1","number":"1","name":" Пролог ",
             "branches":["мусор", {"branch_id":7,"teams":["Team A",{"name":"Team B"},42]}]},
            {"volume":"1","number":"2","name":""}
        ]}"#;
        let chapters = parse_chapters(raw, &MANGALIB).expect("разобрано");
        assert_eq!(chapters.len(), 2);
        assert_eq!(chapters[0].team, "Team A, Team B");
        assert_eq!(chapters[0].branch_id.as_deref(), Some("7"));
        assert_eq!(chapters[0].name, "Пролог");
        assert_eq!(chapters[1].team, UNSIGNED_LABEL);
        assert_eq!(chapters[1].branch_id, None);
    }

    /// Регрессия: провал всех проб не должен навсегда кэшировать мёртвый фолбэк.
    #[tokio::test]
    async fn working_server_does_not_cache_failed_probes() {
        use wiremock::matchers::{method, path};
        use wiremock::{Mock, MockServer, ResponseTemplate};

        let dead = MockServer::start().await;
        let flaky = MockServer::start().await;
        Mock::given(method("GET"))
            .and(path("/p.jpg"))
            .respond_with(ResponseTemplate::new(500))
            .mount(&dead)
            .await;
        Mock::given(method("GET"))
            .and(path("/p.jpg"))
            .respond_with(ResponseTemplate::new(500))
            .up_to_n_times(1)
            .mount(&flaky)
            .await;
        Mock::given(method("GET"))
            .and(path("/p.jpg"))
            .respond_with(ResponseTemplate::new(206))
            .mount(&flaky)
            .await;

        let src = LibSource::new(&MANGALIB, None);
        src.image_servers
            .set(vec![dead.uri(), flaky.uri()])
            .expect("ячейка пуста");

        assert_eq!(src.working_server("/p.jpg").await, dead.uri());
        assert_eq!(src.working_server("/p.jpg").await, flaky.uri());
    }
}
