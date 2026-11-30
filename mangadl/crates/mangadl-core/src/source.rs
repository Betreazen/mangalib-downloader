//! Несущий контракт мультисорса — порт `mangalib_dl/sources/base.py` 1:1.
//! Это god-nodes графа: семантику полей и методов менять нельзя.

use std::collections::HashMap;

use async_trait::async_trait;
use serde::{Deserialize, Serialize};

use crate::error::SourceError;

/// Статус реализации источника: "verified" | "unverified" | "stub".
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum SourceStatus {
    Verified,
    Unverified,
    Stub,
}

impl SourceStatus {
    /// Строковое имя как в Python (`status: str`).
    pub fn as_str(&self) -> &'static str {
        match self {
            SourceStatus::Verified => "verified",
            SourceStatus::Unverified => "unverified",
            SourceStatus::Stub => "stub",
        }
    }
}

/// Найденный тайтл на конкретном сайте.
#[derive(Clone, Debug, Default, Serialize, Deserialize)]
pub struct SearchResult {
    pub source_id: String, // id источника из реестра ("remanga", ...)
    pub manga_id: String,  // внутренний id/slug тайтла на сайте
    pub title: String,
    #[serde(default)]
    pub alt_titles: Vec<String>,
    #[serde(default)]
    pub url: String, // страница тайтла в браузере
    #[serde(default)]
    pub cover: String,
    #[serde(default)]
    pub chapters_count: Option<u32>, // если сайт отдаёт сразу в поиске
    #[serde(default)]
    pub extra: serde_json::Value, // прочее для адаптера
    /// Возрастная метка 18+ (D14): `None` — сайт метку не отдаёт.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub adult: Option<bool>,
}

impl SearchResult {
    /// Основное + альтернативные названия (для группировки в агрегаторе).
    pub fn all_titles(&self) -> impl Iterator<Item = &str> {
        std::iter::once(self.title.as_str()).chain(self.alt_titles.iter().map(String::as_str))
    }
}

/// Глава тайтла в терминах источника.
#[derive(Clone, Debug, Default, Serialize, Deserialize)]
pub struct ChapterInfo {
    pub chapter_id: String, // внутренний id (или "vol/num")
    #[serde(default)]
    pub volume: String,
    #[serde(default)]
    pub number: String,
    #[serde(default)]
    pub name: String,
    #[serde(default)]
    pub team: String, // команда перевода, если известна
    #[serde(default)]
    pub branch_id: Option<String>, // ветка перевода, если сайт их различает
    /// Платная и не куплена — UI не даёт её выбрать. Знают не все сайты:
    /// у остальных `false`, а платность всплывёт при скачке (`Locked`).
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub paid: bool,
}

impl ChapterInfo {
    /// Человекочитаемая метка — порт `ChapterInfo.label`.
    pub fn label(&self) -> String {
        let base = if self.volume.is_empty() {
            format!("Глава {}", self.number)
        } else {
            format!("Том {} Глава {}", self.volume, self.number)
        };
        if self.name.is_empty() {
            base
        } else {
            format!("{base} — {}", self.name)
        }
    }

    /// Ключ идентичности главы `"<том>-<номер>"` (skip-existing, трекер,
    /// state.json, chapter_sources) — только через этот метод/`chapter_key`.
    pub fn key(&self) -> String {
        chapter_key(&self.volume, &self.number)
    }
}

/// Каноническая форма числа для ключа: «10.0» и «10» — одна глава (формат
/// пляшет от сайта к сайту: inkstory отдаёт «700», remanga — «700.0»).
/// Не-числовое («extra», пустая строка) — как есть.
fn canon_num(s: &str) -> String {
    let t = s.trim();
    if t.contains('.') && t.parse::<f64>().is_ok() {
        let t = t.trim_end_matches('0').trim_end_matches('.');
        if t.is_empty() {
            "0".into()
        } else {
            t.into()
        }
    } else {
        t.into()
    }
}

/// Единственное место сборки ключа главы: нормализует обе части, иначе
/// «1-10» и «1-10.0» с разных сайтов считались бы разными главами
/// (дубль-папки, вечная «новая глава» в трекере).
pub fn chapter_key(volume: &str, number: &str) -> String {
    format!("{}-{}", canon_num(volume), canon_num(number))
}

/// Нормализация уже сохранённого ключа: легаси-записи manga.json могли
/// попасть на диск до канонизации («1-10.0»). Пустой том — ключ вида «-5».
pub fn canon_key(key: &str) -> String {
    match key.split_once('-') {
        Some((v, n)) => chapter_key(v, n),
        None => canon_num(key),
    }
}

/// Страница главы: абсолютный URL + заголовки для скачивания (напр. Referer).
#[derive(Clone, Debug, Default, Serialize, Deserialize)]
pub struct PageInfo {
    pub index: u32,
    pub url: String,
    #[serde(default)]
    pub headers: HashMap<String, String>,
    /// Запасной URL, если основной не отдал страницу (mangadex: узел
    /// MD@Home → `uploads.mangadex.org`, D65). Заголовки те же.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub fallback: Option<String>,
}

/// Запись каталога сайта для сводного топа (Ф4): оценка в родной шкале
/// сайта + число голосов (0 = сайт голоса не отдаёт, оценка не взвешивается).
#[derive(Clone, Debug, Default, Serialize, Deserialize)]
pub struct CatalogEntry {
    pub source_id: String,
    pub manga_id: String,
    pub title: String,
    #[serde(default)]
    pub alt_titles: Vec<String>,
    #[serde(default)]
    pub cover: String,
    #[serde(default)]
    pub url: String,
    pub rating: f32,
    /// Родная шкала оценки (обычно 10, бывает 5).
    pub rating_scale: f32,
    pub votes: u32,
    /// Возрастная метка 18+ (D14), как в `SearchResult`.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub adult: Option<bool>,
}

/// Абстрактный источник. Адаптеры задают id/name/base_url и три метода.
#[async_trait]
pub trait MangaSource: Send + Sync {
    fn id(&self) -> &'static str;
    fn name(&self) -> &'static str;
    fn base_url(&self) -> &'static str;
    /// false = только метаданные, без скачивания страниц.
    fn can_download(&self) -> bool {
        true
    }
    fn status(&self) -> SourceStatus {
        SourceStatus::Verified
    }

    /// Поиск тайтлов по названию.
    async fn search(&self, query: &str, limit: usize) -> Result<Vec<SearchResult>, SourceError>;
    /// Полный список глав тайтла (все ветки перевода).
    async fn get_chapters(&self, manga_id: &str) -> Result<Vec<ChapterInfo>, SourceError>;
    /// Страницы конкретной главы (абсолютные URL картинок).
    async fn get_pages(
        &self,
        manga_id: &str,
        chapter: &ChapterInfo,
    ) -> Result<Vec<PageInfo>, SourceError>;

    /// Топ каталога по рейтингу для сводного топ-100 (Ф4). Опционален:
    /// дефолт — NotImplemented, реализуют только сайты с каталогом
    /// (mangalib/remanga/senkuro); остальные 11 адаптеров не трогаются.
    async fn catalog_top(&self, _limit: usize) -> Result<Vec<CatalogEntry>, SourceError> {
        Err(SourceError::NotImplemented(
            self.name().into(),
            "каталог".into(),
        ))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn adult_is_optional_and_not_serialized_when_unknown() {
        // Старый JSON без поля читается, а None не пишется: фикстуры и кэши v2 не меняются.
        let r: SearchResult =
            serde_json::from_str(r#"{"source_id":"a","manga_id":"b","title":"T"}"#).unwrap();
        assert_eq!(r.adult, None);
        assert!(!serde_json::to_string(&r).unwrap().contains("adult"));
        let r = SearchResult {
            adult: Some(true),
            ..r
        };
        assert!(serde_json::to_string(&r)
            .unwrap()
            .contains(r#""adult":true"#));
    }

    #[test]
    fn label_with_volume_and_name() {
        let ch = ChapterInfo {
            chapter_id: "1".into(),
            volume: "1".into(),
            number: "2".into(),
            name: "Пролог".into(),
            ..Default::default()
        };
        assert_eq!(ch.label(), "Том 1 Глава 2 — Пролог");
    }

    #[test]
    fn label_without_volume() {
        let ch = ChapterInfo {
            chapter_id: "1".into(),
            number: "5".into(),
            ..Default::default()
        };
        assert_eq!(ch.label(), "Глава 5");
    }

    #[test]
    fn chapter_key_canonizes_number_formats() {
        // «10» и «10.0» с разных сайтов — одна глава (инвариант дедупа).
        assert_eq!(chapter_key("1", "10"), chapter_key("1", "10.0"));
        assert_eq!(chapter_key("1", "10.0"), "1-10");
        assert_eq!(chapter_key("1", "10.50"), "1-10.5"); // дробная не теряется
        assert_eq!(chapter_key("", "5"), "-5"); // пустой том — «-5» (инвариант ТЗ)
        assert_eq!(chapter_key("1.0", "extra"), "1-extra"); // не-число как есть
    }

    #[test]
    fn canon_key_normalizes_legacy_stored_keys() {
        assert_eq!(canon_key("1-10.0"), "1-10");
        assert_eq!(canon_key("-5.0"), "-5");
        assert_eq!(canon_key("1-10.5"), "1-10.5");
    }
}
