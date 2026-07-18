//! Реестр источников — порт `mangalib_dl/sources/registry.py`.
//! Единая точка «какие сайты умеем и как их создать»; агрегатор ходит сюда
//! и не знает про конкретные модули. Порядок = приоритет в поиске.
//! Фаза 2: senkuro + семейство *Lib; остальные адаптеры добавит Фаза 3.

use serde::Serialize;

use crate::source::{MangaSource, SourceStatus};
use crate::sources::{liblib, senkuro};

/// Сводка по источнику для UI/CLI — порт `source_meta()`.
#[derive(Clone, Debug, Serialize)]
pub struct SourceMeta {
    pub id: &'static str,
    pub name: &'static str,
    pub base_url: &'static str,
    pub lang: &'static str,
    pub can_download: bool,
    pub status: SourceStatus,
    pub notes: &'static str,
}

struct Entry {
    meta: SourceMeta,
    make: fn(Option<String>) -> Box<dyn MangaSource>,
}

fn lib_entry(
    site: &'static liblib::LibSite,
    make: fn(Option<String>) -> Box<dyn MangaSource>,
) -> Entry {
    Entry {
        meta: SourceMeta {
            id: site.id,
            name: site.name,
            base_url: site.base_url,
            lang: "ru",
            can_download: site.can_download,
            status: SourceStatus::Verified,
            notes: site.notes,
        },
        make,
    }
}

/// Все источники в порядке приоритета (относительный порядок как в Python).
fn entries() -> Vec<Entry> {
    vec![
        lib_entry(&liblib::MANGALIB, |t| {
            Box::new(liblib::LibSource::new(&liblib::MANGALIB, t))
        }),
        Entry {
            meta: SourceMeta {
                id: senkuro::ID,
                name: senkuro::NAME,
                base_url: senkuro::BASE_URL,
                lang: "ru",
                can_download: true,
                status: SourceStatus::Verified,
                notes: "",
            },
            make: |t| Box::new(senkuro::SenkuroSource::new(t)),
        },
        lib_entry(&liblib::YAOILIB, |t| {
            Box::new(liblib::LibSource::new(&liblib::YAOILIB, t))
        }),
        lib_entry(&liblib::HENTAILIB, |t| {
            Box::new(liblib::LibSource::new(&liblib::HENTAILIB, t))
        }),
        lib_entry(&liblib::RANOBELIB, |t| {
            Box::new(liblib::LibSource::new(&liblib::RANOBELIB, t))
        }),
        lib_entry(&liblib::ANIMELIB, |t| {
            Box::new(liblib::LibSource::new(&liblib::ANIMELIB, t))
        }),
    ]
}

/// id всех источников; `downloadable_only` — только те, откуда можно качать
/// (порт `all_source_ids`).
pub fn all_source_ids(downloadable_only: bool) -> Vec<&'static str> {
    entries()
        .iter()
        .filter(|e| {
            !downloadable_only || (e.meta.can_download && e.meta.status != SourceStatus::Stub)
        })
        .map(|e| e.meta.id)
        .collect()
}

/// Сводка по всем источникам для UI/документации.
pub fn source_meta() -> Vec<SourceMeta> {
    entries().into_iter().map(|e| e.meta).collect()
}

/// Создать источник по id (порт `create_source`); None = неизвестный id.
pub fn create_source(source_id: &str, token: Option<String>) -> Option<Box<dyn MangaSource>> {
    entries()
        .into_iter()
        .find(|e| e.meta.id == source_id)
        .map(|e| (e.make)(token))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn priority_order_matches_python_subset() {
        // Относительный порядок из registry.py (без адаптеров Фазы 3).
        assert_eq!(
            all_source_ids(false),
            vec![
                "mangalib",
                "senkuro",
                "yaoilib",
                "hentailib",
                "ranobelib",
                "animelib"
            ]
        );
    }

    #[test]
    fn downloadable_only_filters_meta_sources() {
        let ids = all_source_ids(true);
        assert!(!ids.contains(&"ranobelib") && !ids.contains(&"animelib"));
        assert!(ids.contains(&"mangalib") && ids.contains(&"senkuro"));
    }

    #[test]
    fn create_source_switches_by_id() {
        let src = create_source("senkuro", None).expect("senkuro есть в реестре");
        assert_eq!(src.id(), "senkuro");
        assert!(create_source("nope", None).is_none());
    }
}
