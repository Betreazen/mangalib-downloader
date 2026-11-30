//! Адаптер inkstory.net / manga.ovh — порт `mangalib_dl/sources/inkstory.py`
//! (общий API api.inkstory.net, срез v2). Поток: /v2/books?search ->
//! /v2/branches?bookId -> /v2/chapters?bookId -> /v2/chapters/{id} (pages).
//! Чистые `parse_*` принимают сырой текст ответа — тестируются на фикстурах.

use async_trait::async_trait;
use serde_json::Value;

use crate::config;
use crate::error::SourceError;
use crate::http;
use crate::source::{ChapterInfo, MangaSource, PageInfo, SearchResult, SourceStatus};

use super::{base_client, str_or_empty};

const API: &str = "https://api.inkstory.net/v2";

pub const ID: &str = "inkstory";
pub const NAME: &str = "InkStory / manga.ovh";
pub const BASE_URL: &str = "https://inkstory.net";
pub const NOTES: &str = "С 2026-11 недоступен: api.inkstory.net снят с DNS, сайт закрыт \
     DDoS-Guard + Anubis (нужен встроенный браузер). Вне «поиска по всем».";

fn parse_json(raw: &str) -> Result<Value, SourceError> {
    serde_json::from_str(raw).map_err(|e| SourceError::Parse(NAME.into(), e.to_string()))
}

/// Порт `_num`: целые числа без дробной части ("700"), иначе как есть ("12.5").
pub fn num(v: Option<&Value>) -> String {
    let f = match v {
        None | Some(Value::Null) => return String::new(),
        Some(Value::Number(n)) => n.as_f64().unwrap_or(0.0),
        Some(Value::String(s)) => match s.trim().parse::<f64>() {
            Ok(f) => f,
            Err(_) => return String::new(),
        },
        Some(_) => return String::new(),
    };
    if f.fract() == 0.0 {
        format!("{}", f as i64)
    } else {
        format!("{f}")
    }
}

/// Порт `_name`: name бывает dict {ru,en,original} или строкой.
fn book_name(book: &Value) -> (String, Vec<String>) {
    let slug = str_or_empty(book.get("slug"));
    match book.get("name") {
        Some(Value::Object(n)) => {
            let get = |k: &str| {
                n.get(k)
                    .and_then(Value::as_str)
                    .filter(|s| !s.is_empty())
                    .map(str::to_string)
            };
            let main = get("ru")
                .or_else(|| get("en"))
                .or_else(|| get("original"))
                .unwrap_or_else(|| slug.clone());
            let alts = [get("en"), get("original")]
                .into_iter()
                .flatten()
                .filter(|v| *v != main)
                .collect();
            (main, alts)
        }
        Some(Value::String(s)) if !s.is_empty() => (s.clone(), vec![]),
        _ => (slug, vec![]),
    }
}

/// Разбор ответа /v2/books?search -> SearchResult'ы.
pub fn parse_search(raw: &str, limit: usize) -> Result<Vec<SearchResult>, SourceError> {
    let v = parse_json(raw)?;
    let books = v.as_array().cloned().unwrap_or_default();
    let mut out = Vec::new();
    for b in books.iter().take(limit) {
        // Грязная запись без slug пропускается, а не роняет всю выдачу.
        let Some(slug) = b.get("slug").and_then(Value::as_str) else {
            tracing::debug!("inkstory: книга без slug пропущена");
            continue;
        };
        let (title, alts) = book_name(b);
        out.push(SearchResult {
            source_id: ID.into(),
            manga_id: slug.into(),
            title,
            alt_titles: alts,
            url: format!("{BASE_URL}/book/{slug}"),
            cover: str_or_empty(b.get("poster")),
            extra: serde_json::json!({
                "book_uuid": b.get("id").cloned().unwrap_or(Value::Null)
            }),
            ..Default::default()
        });
    }
    Ok(out)
}

/// Разбор /v2/branches?bookId -> (branchId, команда по издателям).
pub fn parse_branches(raw: &str) -> Result<Vec<(String, String)>, SourceError> {
    let v = parse_json(raw)?;
    Ok(v.as_array()
        .into_iter()
        .flatten()
        .filter_map(|b| {
            let id = b.get("id").and_then(Value::as_str)?;
            let team = b
                .get("publishers")
                .and_then(Value::as_array)
                .into_iter()
                .flatten()
                .filter_map(|p| p.get("name").and_then(Value::as_str))
                .filter(|n| !n.is_empty())
                .collect::<Vec<_>>()
                .join(", ");
            Some((id.to_string(), team))
        })
        .collect())
}

/// Разбор /v2/chapters?bookId (команда подтягивается по branchId).
pub fn parse_chapters(
    raw: &str,
    team_by_branch: &[(String, String)],
) -> Result<Vec<ChapterInfo>, SourceError> {
    let v = parse_json(raw)?;
    let mut out = Vec::new();
    for c in v.as_array().into_iter().flatten() {
        // Битая глава пропускается, а не сносит весь список: иначе агрегатор
        // посчитает «0 глав» и сайт проиграет выбор best.
        let Some(id) = c.get("id").and_then(Value::as_str) else {
            tracing::debug!("inkstory: глава без id пропущена");
            continue;
        };
        // volume: str(int(volume)) — целая часть; null -> "".
        let volume = match c.get("volume") {
            None | Some(Value::Null) => String::new(),
            other => {
                let n = num(other);
                n.split('.').next().unwrap_or("").to_string()
            }
        };
        let branch_id = c.get("branchId").and_then(Value::as_str);
        let team = branch_id
            .and_then(|bid| {
                team_by_branch
                    .iter()
                    .find(|(id, _)| id == bid)
                    .map(|(_, t)| t.clone())
            })
            .unwrap_or_default();
        out.push(ChapterInfo {
            chapter_id: id.into(),
            volume,
            number: num(c.get("number")),
            name: str_or_empty(c.get("name")).trim().to_string(),
            team,
            branch_id: branch_id.map(str::to_string),
            paid: false,
        });
    }
    Ok(out)
}

/// Деобфускация URL картинки: inkstory подменяет версия-ниббл UUID имени файла
/// (позиция 14, у UUID v4 всегда '4') буквой — из-за чего CDN отдаёт «шифр»
/// вместо JPEG. Возвращаем '4' -> приходит валидная картинка.
///
/// Маркер сайт меняет (был 's', в июле 2026 стал 'x'), поэтому проверяем не
/// конкретную букву, а «не hex-цифра»: валидный UUID под правило не попадает.
fn deobfuscate_image_url(url: &str) -> String {
    let Some((base, file)) = url.rsplit_once('/') else {
        return url.to_string();
    };
    let mut chars: Vec<char> = file.chars().collect();
    match chars.get(14) {
        Some(c) if !c.is_ascii_hexdigit() => {
            chars[14] = '4';
            format!("{base}/{}", chars.into_iter().collect::<String>())
        }
        _ => url.to_string(),
    }
}

/// Разбор /v2/chapters/{id} -> страницы (index с сайта 0-базный -> +1).
pub fn parse_pages(raw: &str) -> Result<Vec<PageInfo>, SourceError> {
    let v = parse_json(raw)?;
    let pages = v
        .get("pages")
        .and_then(Value::as_array)
        .cloned()
        .unwrap_or_default();
    Ok(pages
        .iter()
        .enumerate()
        .filter_map(|(i, p)| {
            let image = p
                .get("image")
                .and_then(Value::as_str)
                .filter(|s| !s.is_empty())?;
            let idx = p.get("index").and_then(Value::as_i64).unwrap_or(i as i64) + 1;
            Some(PageInfo {
                index: idx as u32,
                url: deobfuscate_image_url(image),
                ..Default::default()
            })
        })
        .collect())
}

pub struct InkStorySource {
    client: reqwest::Client,
    policy: http::RetryPolicy,
}

impl InkStorySource {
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

    /// manga_id может быть уже uuid или slug — если slug, резолвим в uuid.
    async fn book_uuid(&self, manga_id: &str) -> Result<String, SourceError> {
        if manga_id.contains('-') && manga_id.len() == 36 {
            return Ok(manga_id.into());
        }
        let raw = self
            .get_text(&format!("{API}/books/{manga_id}"), &[])
            .await?;
        parse_json(&raw)?
            .get("id")
            .and_then(Value::as_str)
            .map(str::to_string)
            .ok_or_else(|| SourceError::Parse(NAME.into(), "у книги нет id".into()))
    }
}

#[async_trait]
impl MangaSource for InkStorySource {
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
        SourceStatus::Unverified // см. NOTES
    }

    async fn search(&self, query: &str, limit: usize) -> Result<Vec<SearchResult>, SourceError> {
        let q = vec![("search".to_string(), query.to_string())];
        let raw = self.get_text(&format!("{API}/books"), &q).await?;
        parse_search(&raw, limit)
    }

    async fn get_chapters(&self, manga_id: &str) -> Result<Vec<ChapterInfo>, SourceError> {
        let uuid = self.book_uuid(manga_id).await?;
        let q = vec![("bookId".to_string(), uuid.clone())];
        let branches_raw = self.get_text(&format!("{API}/branches"), &q).await?;
        let team_by_branch = parse_branches(&branches_raw)?;
        let chapters_raw = self.get_text(&format!("{API}/chapters"), &q).await?;
        parse_chapters(&chapters_raw, &team_by_branch)
    }

    async fn get_pages(
        &self,
        _manga_id: &str,
        chapter: &ChapterInfo,
    ) -> Result<Vec<PageInfo>, SourceError> {
        let raw = self
            .get_text(&format!("{API}/chapters/{}", chapter.chapter_id), &[])
            .await?;
        parse_pages(&raw)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn num_formats_integers() {
        // Порт test_inkstory_num_formats_integers.
        assert_eq!(num(Some(&json!(700.0))), "700");
        assert_eq!(num(Some(&json!(12.5))), "12.5");
        assert_eq!(num(Some(&Value::Null)), "");
        assert_eq!(num(None), "");
    }

    #[test]
    fn chapters_skip_record_without_id_keep_rest() {
        // Одна грязная запись не сносит весь список глав.
        let raw = r#"[{"number":1},{"id":"ok","number":2,"branchId":"b"}]"#;
        let out = parse_chapters(raw, &[]).expect("список разбирается");
        assert_eq!(out.len(), 1);
        assert_eq!(out[0].chapter_id, "ok");
    }

    #[test]
    fn name_prefers_ru_then_en() {
        let book = json!({"slug": "s", "name": {"en": "Berserk", "ru": "Берсерк", "original": "ベルセルク"}});
        let (main, alts) = book_name(&book);
        assert_eq!(main, "Берсерк");
        assert_eq!(alts, vec!["Berserk", "ベルセルク"]);
        let plain = json!({"slug": "s", "name": "Имя"});
        assert_eq!(book_name(&plain), ("Имя".to_string(), vec![]));
    }

    #[test]
    fn deobfuscates_image_url_version_nibble() {
        // Любая не-hex буква на позиции версии UUID (14) -> '4' (иначе CDN
        // отдаёт «шифр»): 's' — старый маркер сайта, 'x' — текущий.
        for marker in ['s', 'x'] {
            let raw = format!(
                r#"{{"pages":[{{"image":"https://gstatic.inuko.me/chapters/5d9475ac-88f8-4888-9713-ec08a5531d75/07b260c3-f45f-{marker}a34-aadd-1d0156c49c8a.jpeg","index":0}}]}}"#
            );
            let pages = parse_pages(&raw).expect("разобрано");
            assert_eq!(
                pages[0].url,
                "https://gstatic.inuko.me/chapters/5d9475ac-88f8-4888-9713-ec08a5531d75/07b260c3-f45f-4a34-aadd-1d0156c49c8a.jpeg"
            );
            // 'gstatic' в хосте не трогаем (правим только позицию 14 имени файла).
            assert!(pages[0].url.contains("gstatic.inuko.me"));
        }
        // Валидный UUID (hex на позиции 14) остаётся как есть.
        let ok = r#"{"pages":[{"image":"https://static.inuko.me/c/07b260c3-f45f-4a34-aadd-1d0156c49c8a.jpeg","index":0}]}"#;
        assert!(parse_pages(ok).expect("разобрано")[0]
            .url
            .contains("-4a34-"));
    }
}
