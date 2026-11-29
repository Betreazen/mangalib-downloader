//! Реестр источников — порт `mangalib_dl/sources/registry.py`.
//! Единая точка «какие сайты умеем и как их создать»; агрегатор ходит сюда
//! и не знает про конкретные модули. Порядок = приоритет в поиске (как _ALL).

use serde::Serialize;

use crate::source::{MangaSource, SourceStatus};
use crate::sources::{
    comx, inkstory, liblib, mangabuff, mangadex, mangahub, mangapoisk, mock, newmanga, readmanga,
    remanga, senkuro, webtoons,
};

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
    /// Сайт целиком 18+ (D14): при выключенном 18+ не опрашивается.
    pub adult: bool,
}

type MakeFn = Box<dyn Fn(Option<String>) -> Box<dyn MangaSource> + Send + Sync>;

struct Entry {
    meta: SourceMeta,
    make: MakeFn,
}

fn lib_entry(site: &'static liblib::LibSite) -> Entry {
    Entry {
        meta: SourceMeta {
            id: site.id,
            name: site.name,
            base_url: site.base_url,
            lang: "ru",
            can_download: site.can_download,
            status: SourceStatus::Verified,
            notes: site.notes,
            adult: site.adult,
        },
        make: Box::new(move |t| Box::new(liblib::LibSource::new(site, t))),
    }
}

/// Все источники в порядке приоритета — реестр статичен, собирается один раз.
/// E2E-стенд (env `MANGADL_E2E_MOCK`) подменяет его одним mock-источником —
/// приложение не видит и не трогает настоящие сайты.
fn entries() -> &'static [Entry] {
    static REGISTRY: std::sync::OnceLock<Vec<Entry>> = std::sync::OnceLock::new();
    REGISTRY.get_or_init(|| match mock::base_from_env() {
        Some(base) => vec![mock_entry(base)],
        None => build_entries(),
    })
}

fn mock_entry(base: &'static str) -> Entry {
    Entry {
        meta: SourceMeta {
            id: mock::ID,
            name: mock::NAME,
            base_url: base,
            lang: "ru",
            can_download: true,
            status: SourceStatus::Verified,
            notes: "E2E-стенд, tools/e2e",
            adult: false,
        },
        make: Box::new(move |_| Box::new(mock::MockSource::new(base))),
    }
}

/// Порядок как в registry.py.
fn build_entries() -> Vec<Entry> {
    let entry = |id, name, base_url, lang, can_download, status, notes, make: MakeFn| Entry {
        meta: SourceMeta {
            id,
            name,
            base_url,
            lang,
            can_download,
            status,
            notes,
            adult: false,
        },
        make,
    };
    let verified = SourceStatus::Verified;
    let mut v = vec![
        lib_entry(&liblib::MANGALIB),
        entry(
            remanga::ID,
            remanga::NAME,
            remanga::BASE_URL,
            "ru",
            true,
            verified,
            "",
            Box::new(|t| Box::new(remanga::ReMangaSource::new(t))),
        ),
        entry(
            senkuro::ID,
            senkuro::NAME,
            senkuro::BASE_URL,
            "ru",
            true,
            verified,
            "",
            Box::new(|t| Box::new(senkuro::SenkuroSource::new(t))),
        ),
        entry(
            inkstory::ID,
            inkstory::NAME,
            inkstory::BASE_URL,
            "ru",
            true,
            SourceStatus::Unverified,
            inkstory::NOTES,
            Box::new(|t| Box::new(inkstory::InkStorySource::new(t))),
        ),
        entry(
            mangahub::ID,
            mangahub::NAME,
            mangahub::BASE_URL,
            "ru",
            true,
            verified,
            mangahub::NOTES,
            Box::new(|t| Box::new(mangahub::MangaHubSource::new(t))),
        ),
        entry(
            mangadex::ID,
            mangadex::NAME,
            mangadex::BASE_URL,
            "en",
            true,
            SourceStatus::Unverified,
            mangadex::NOTES,
            Box::new(|t| Box::new(mangadex::MangaDexSource::new(t))),
        ),
        lib_entry(&liblib::YAOILIB),
        lib_entry(&liblib::HENTAILIB),
    ];
    // Хвост в порядке registry.py: все адаптеры реализованы (unverified до live),
    // заглушек не осталось. comx — search/chapters есть, страницы-архив (§comx.rs).
    let unverified = SourceStatus::Unverified;
    v.push(entry(
        readmanga::ID,
        readmanga::NAME,
        readmanga::BASE_URL,
        "ru",
        true,
        unverified,
        readmanga::NOTES,
        Box::new(|t| Box::new(readmanga::ReadMangaSource::new(t))),
    ));
    v.push(entry(
        mangabuff::ID,
        mangabuff::NAME,
        mangabuff::BASE_URL,
        "ru",
        true,
        unverified,
        mangabuff::NOTES,
        Box::new(|t| Box::new(mangabuff::MangaBuffSource::new(t))),
    ));
    v.push(entry(
        newmanga::ID,
        newmanga::NAME,
        newmanga::BASE_URL,
        "ru",
        true,
        unverified,
        newmanga::NOTES,
        Box::new(|t| Box::new(newmanga::NewMangaSource::new(t))),
    ));
    v.push(entry(
        mangapoisk::ID,
        mangapoisk::NAME,
        mangapoisk::BASE_URL,
        "ru",
        true,
        unverified,
        mangapoisk::NOTES,
        Box::new(|t| Box::new(mangapoisk::MangaPoiskSource::new(t))),
    ));
    v.push(entry(
        comx::ID,
        comx::NAME,
        comx::BASE_URL,
        "ru",
        true, // глава = ZIP-архив; download.rs распаковывает (нужен логин на сайте)
        unverified,
        comx::NOTES,
        Box::new(|t| Box::new(comx::ComXSource::new(t))),
    ));
    v.push(entry(
        webtoons::ID,
        webtoons::NAME,
        webtoons::BASE_URL,
        "en",
        true,
        unverified,
        webtoons::NOTES,
        Box::new(|t| Box::new(webtoons::WebtoonsSource::new(t))),
    ));
    v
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
    entries().iter().map(|e| e.meta.clone()).collect()
}

/// Создать источник по id (порт `create_source`); None = неизвестный id.
pub fn create_source(source_id: &str, token: Option<String>) -> Option<Box<dyn MangaSource>> {
    entries()
        .iter()
        .find(|e| e.meta.id == source_id)
        .map(|e| (e.make)(token))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn priority_order_matches_python() {
        // Полный порядок из registry.py (_ALL + STUB_SOURCES).
        assert_eq!(
            all_source_ids(false),
            vec![
                "mangalib",
                "remanga",
                "senkuro",
                "inkstory",
                "mangahub",
                "mangadex",
                "yaoilib",
                "hentailib",
                "readmanga",
                "mangabuff",
                "newmanga",
                "mangapoisk",
                "comx",
                "webtoons",
            ]
        );
    }

    #[test]
    fn downloadable_only_filters_meta_and_stub_sources() {
        let ids = all_source_ids(true);
        // comx теперь качается: глава-архив ZIP распаковывается в download.rs
        // (под логином на сайте). Все реализованные адаптеры — в списке.
        for present in [
            "mangalib",
            "remanga",
            "senkuro",
            "inkstory",
            "mangahub",
            "mangadex",
            "readmanga",
            "mangabuff",
            "newmanga",
            "mangapoisk",
            "webtoons",
            "comx",
        ] {
            assert!(ids.contains(&present), "{present} должен качаться");
        }
    }

    #[test]
    fn create_source_switches_by_id() {
        for (id, status) in [
            ("senkuro", SourceStatus::Verified),
            ("remanga", SourceStatus::Verified),
            ("inkstory", SourceStatus::Unverified),
            ("mangadex", SourceStatus::Unverified),
            ("webtoons", SourceStatus::Unverified),
            ("mangabuff", SourceStatus::Unverified),
            ("newmanga", SourceStatus::Unverified),
            ("readmanga", SourceStatus::Unverified),
            ("comx", SourceStatus::Unverified),
        ] {
            let src = create_source(id, None).expect("есть в реестре");
            assert_eq!(src.id(), id);
            assert_eq!(src.status(), status);
        }
        assert!(create_source("nope", None).is_none());
    }

    #[test]
    fn statuses_for_doctor_are_correct() {
        // «doctor показывает верный статус по всем».
        // Все сайты ТЗ реализованы — заглушек не осталось.
        let metas = source_meta();
        let stub_count = metas
            .iter()
            .filter(|m| m.status == SourceStatus::Stub)
            .count();
        assert_eq!(stub_count, 0);
        let dex = metas.iter().find(|m| m.id == "mangadex").expect("mangadex");
        assert_eq!(dex.status, SourceStatus::Unverified);
        assert_eq!(dex.lang, "en");
        // comx: глава-архив ZIP распаковывается в download.rs -> качается.
        let comx = metas.iter().find(|m| m.id == "comx").expect("comx");
        assert_eq!(comx.status, SourceStatus::Unverified);
        assert!(comx.can_download);
    }
}
