//! Адаптер mangadex.org — порт `mangalib_dl/sources/mangadex.py`
//! (официальный REST API v5). Из некоторых сетей хост отдаёт HTML-заглушку
//! (гео/прокси-блок), поэтому статус unverified — логика по спецификации API.
//! Чистые `parse_*` принимают сырой текст ответа — тестируются на фикстурах.

use async_trait::async_trait;
use serde_json::Value;

use crate::error::SourceError;
use crate::http;
use crate::source::{ChapterInfo, MangaSource, PageInfo, SearchResult, SourceStatus};

use super::{base_client, py_str_or_empty, str_or_empty};

const API: &str = "https://api.mangadex.org";
/// Основной сервер файлов: запасной путь, если узел MD@Home не отдал страницу.
const UPLOADS: &str = "https://uploads.mangadex.org";

pub const ID: &str = "mangadex";
pub const NAME: &str = "MangaDex";
pub const BASE_URL: &str = "https://mangadex.org";
pub const NOTES: &str = "Требует НЕ браузерный User-Agent (WAF режет спуф-UA -> 400).";

/// Собственный UA: MangaDex WAF отдаёт 400 на спуф-браузерный `config::USER_AGENT`,
/// но пропускает описательный клиентский UA (их API этого и требует).
const MANGADEX_UA: &str = "mangadl/0.1 (multi-source manga downloader)";

/// Размер страницы фида глав (limit=500 в Python).
pub const FEED_PAGE_SIZE: usize = 500;
/// Страховка от бесконечной пагинации, если сервер игнорирует offset
/// (см. webtoons::MAX_LIST_PAGES). 100×500 = 50к глав — хватит любому фиду.
const MAX_FEED_PAGES: usize = 100;

fn parse_json(raw: &str) -> Result<Value, SourceError> {
    serde_json::from_str(raw).map_err(|e| SourceError::Parse(NAME.into(), e.to_string()))
}

/// Разбор ответа /manga?title -> SearchResult'ы.
/// Название: en -> первое из title -> id; альтернативы — первые значения
/// altTitles (не больше 5, как alts[:5] в Python).
pub fn parse_search(raw: &str, limit: usize) -> Result<Vec<SearchResult>, SourceError> {
    let v = parse_json(raw)?;
    let items = v
        .get("data")
        .and_then(Value::as_array)
        .cloned()
        .unwrap_or_default();
    let mut out = Vec::new();
    for m in items.iter().take(limit) {
        // Грязная запись без id пропускается, а не роняет всю выдачу
        // (иначе агрегатор посчитает «0 глав» и сайт проиграет выбор best).
        let Some(id) = m.get("id").and_then(Value::as_str) else {
            tracing::debug!("mangadex: манга без id пропущена");
            continue;
        };
        let attr = m.get("attributes").cloned().unwrap_or_default();
        let titles = attr.get("title").and_then(Value::as_object);
        let main = titles
            .and_then(|t| {
                t.get("en")
                    .and_then(Value::as_str)
                    .filter(|s| !s.is_empty())
            })
            .or_else(|| titles.and_then(|t| t.values().next().and_then(Value::as_str)))
            .unwrap_or(id);
        let alts: Vec<String> = attr
            .get("altTitles")
            .and_then(Value::as_array)
            .into_iter()
            .flatten()
            .filter_map(|a| {
                a.as_object()
                    .and_then(|o| o.values().next())
                    .and_then(Value::as_str)
                    .map(str::to_string)
            })
            .take(5)
            .collect();
        out.push(SearchResult {
            source_id: ID.into(),
            manga_id: id.into(),
            title: main.into(),
            alt_titles: alts,
            url: format!("{BASE_URL}/title/{id}"),
            ..Default::default()
        });
    }
    Ok(out)
}

/// Разбор одной страницы /manga/{id}/feed -> главы.
pub fn parse_feed(raw: &str) -> Result<Vec<ChapterInfo>, SourceError> {
    let v = parse_json(raw)?;
    let items = v
        .get("data")
        .and_then(Value::as_array)
        .cloned()
        .unwrap_or_default();
    let mut out = Vec::new();
    for c in &items {
        // Битая глава пропускается, а не сносит весь фид: parse_feed зовётся
        // постранично, ошибка на странице N выбрасывала бы и страницы 1..N-1.
        let Some(id) = c.get("id").and_then(Value::as_str) else {
            tracing::debug!("mangadex: глава без id пропущена");
            continue;
        };
        let attr = c.get("attributes").cloned().unwrap_or_default();
        // Команда перевода (scanlation_group) — это и есть «перевод» в UI.
        // branch_id = id группы (стабильный ключ переключения), team = её имя.
        // На MangaDex ветка перевода = команда, а НЕ язык: язык как branch
        // сваливал бы все команды в одну «ветку» с дублями номеров глав.
        let group = c
            .get("relationships")
            .and_then(Value::as_array)
            .into_iter()
            .flatten()
            .find(|rel| rel.get("type").and_then(Value::as_str) == Some("scanlation_group"));
        let team = group
            .map(|rel| str_or_empty(rel.get("attributes").unwrap_or(&Value::Null).get("name")))
            .unwrap_or_default();
        let branch_id = group
            .and_then(|rel| rel.get("id").and_then(Value::as_str))
            .map(str::to_string)
            // Без группы разводим ветки по языку — чтобы не слиплись в одну.
            .or_else(|| {
                attr.get("translatedLanguage")
                    .and_then(Value::as_str)
                    .map(str::to_string)
            });
        out.push(ChapterInfo {
            chapter_id: id.into(),
            volume: py_str_or_empty(attr.get("volume")),
            number: py_str_or_empty(attr.get("chapter")),
            name: str_or_empty(attr.get("title")).trim().to_string(),
            team,
            branch_id,
            paid: false,
        });
    }
    Ok(out)
}

/// Разбор /at-home/server/{id} -> абсолютные URL страниц.
pub fn parse_at_home(raw: &str) -> Result<Vec<PageInfo>, SourceError> {
    let v = parse_json(raw)?;
    let base = v
        .get("baseUrl")
        .and_then(Value::as_str)
        .ok_or_else(|| SourceError::Parse(NAME.into(), "нет baseUrl".into()))?;
    let ch = v.get("chapter").cloned().unwrap_or_default();
    let hash = ch
        .get("hash")
        .and_then(Value::as_str)
        .ok_or_else(|| SourceError::Parse(NAME.into(), "нет hash главы".into()))?;
    Ok(ch
        .get("data")
        .and_then(Value::as_array)
        .into_iter()
        .flatten()
        .enumerate()
        .filter_map(|(i, f)| {
            let fname = f.as_str()?;
            Some(PageInfo {
                index: (i + 1) as u32,
                url: format!("{base}/data/{hash}/{fname}"),
                // Узел MD@Home бывает отдаёт 404 на всю главу (D65) — по
                // документации те же файлы лежат на основном сервере.
                fallback: (base != UPLOADS).then(|| format!("{UPLOADS}/data/{hash}/{fname}")),
                ..Default::default()
            })
        })
        .collect())
}

pub struct MangaDexSource {
    client: reqwest::Client,
    policy: http::RetryPolicy,
}

impl MangaDexSource {
    pub fn new(token: Option<String>) -> Self {
        Self {
            // НЕ config::USER_AGENT: браузерный UA ловит 400 от WAF MangaDex.
            client: base_client(MANGADEX_UA, token.as_deref()),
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
impl MangaSource for MangaDexSource {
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
            ("title".to_string(), query.to_string()),
            ("limit".to_string(), limit.min(10).to_string()),
        ];
        let raw = self.get_text(&format!("{API}/manga"), &q).await?;
        parse_search(&raw, limit)
    }

    async fn get_chapters(&self, manga_id: &str) -> Result<Vec<ChapterInfo>, SourceError> {
        let mut out = Vec::new();
        let mut offset: usize = 0;
        for _ in 0..MAX_FEED_PAGES {
            let q = vec![
                ("limit".to_string(), FEED_PAGE_SIZE.to_string()),
                ("offset".to_string(), offset.to_string()),
                ("translatedLanguage[]".to_string(), "ru".to_string()),
                ("translatedLanguage[]".to_string(), "en".to_string()),
                ("order[chapter]".to_string(), "asc".to_string()),
                ("includes[]".to_string(), "scanlation_group".to_string()),
            ];
            let raw = self
                .get_text(&format!("{API}/manga/{manga_id}/feed"), &q)
                .await?;
            let chunk = parse_feed(&raw)?;
            let n = chunk.len();
            out.extend(chunk);
            if n < FEED_PAGE_SIZE {
                return Ok(out);
            }
            offset += FEED_PAGE_SIZE;
        }
        tracing::warn!(
            manga_id,
            "фид упёрся в потолок страниц — список глав может быть неполным"
        );
        Ok(out)
    }

    async fn get_pages(
        &self,
        _manga_id: &str,
        chapter: &ChapterInfo,
    ) -> Result<Vec<PageInfo>, SourceError> {
        let raw = self
            .get_text(&format!("{API}/at-home/server/{}", chapter.chapter_id), &[])
            .await?;
        parse_at_home(&raw)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn feed_skips_chapter_without_id_keeps_rest() {
        // parse_feed зовётся постранично: ошибка на одной записи раньше
        // выбрасывала и все уже разобранные страницы фида.
        let raw = r#"{"data":[
            {"attributes":{"chapter":"1"}},
            {"id":"ok","attributes":{"volume":"1","chapter":"2","title":"x"}}
        ]}"#;
        let out = parse_feed(raw).expect("фид разбирается");
        assert_eq!(out.len(), 1);
        assert_eq!(out[0].chapter_id, "ok");
        assert_eq!(out[0].number, "2");
    }
}
