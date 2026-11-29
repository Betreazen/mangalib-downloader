//! Golden-фикстуры Senkuro/*Lib — офлайн-парсер-тесты
//! на реальных ответах API, записанных 2026-07-18.

use mangadl_core::sources::{liblib, senkuro};

// ---- Senkuro (GraphQL, тайтл «Берсерк») ----

#[test]
fn senkuro_parses_search_fixture() {
    let raw = include_str!("../fixtures/senkuro/search.json");
    let out = senkuro::parse_search(raw, 10).expect("поиск разобран");
    assert!(!out.is_empty());
    let first = &out[0];
    assert_eq!(first.source_id, "senkuro");
    assert_eq!(first.title, "Берсерк"); // RU приоритетнее EN
    assert!(first.alt_titles.contains(&"Berserk".to_string()));
    assert_eq!(first.url, "https://senkuro.com/manga/berserk");
    assert!(!first.manga_id.is_empty());
}

#[test]
fn senkuro_search_respects_limit() {
    let raw = include_str!("../fixtures/senkuro/search.json");
    let out = senkuro::parse_search(raw, 1).expect("поиск разобран");
    assert_eq!(out.len(), 1);
}

#[test]
fn senkuro_parses_chapters_fixture() {
    let raw = include_str!("../fixtures/senkuro/chapters.json");
    let chapters = senkuro::parse_chapters(raw).expect("главы разобраны");
    assert_eq!(chapters.len(), 400); // Берсерк на момент записи
    let ch = &chapters[0];
    assert!(!ch.chapter_id.is_empty());
    assert_eq!(ch.volume, "43");
    assert_eq!(ch.number, "399");
    // Ветки Senkuro в этом срезе не отдаёт.
    assert_eq!(ch.branch_id, None);
}

#[test]
fn senkuro_parses_pages_fixture() {
    let raw = include_str!("../fixtures/senkuro/chapter_pages.json");
    let pages = senkuro::parse_pages(raw).expect("страницы разобраны");
    assert_eq!(pages.len(), 23);
    assert_eq!(pages[0].index, 1);
    assert!(pages[0].url.starts_with("https://"));
}

// ---- *Lib (JSON API, поиск «berserk» на site_id=1) ----

#[test]
fn liblib_parses_catalog_fixture() {
    let raw = include_str!("../fixtures/liblib/catalog.json");
    let out = liblib::parse_search(raw, &liblib::MANGALIB, 5).expect("каталог разобран");
    assert_eq!(out.len(), 5); // limit из 13 найденных
    let first = &out[0];
    assert_eq!(first.source_id, "mangalib");
    assert_eq!(first.manga_id, "4205--kuro-no-shoukanshi");
    assert_eq!(first.title, "Чёрный Призыватель"); // rus_name приоритетнее
    assert!(first.alt_titles.contains(&"Kuro no Shoukanshi".to_string()));
    assert_eq!(
        first.url,
        "https://mangalib.me/ru/manga/4205--kuro-no-shoukanshi"
    );
    // chapters_count поиск *Lib не отдаёт — уточняется enrich'ем.
    assert_eq!(first.chapters_count, None);
    // 18+ (D14): ageRestriction есть у всех 13, id 4 («18+») — у трёх.
    let all = liblib::parse_search(raw, &liblib::MANGALIB, 100).expect("разобран");
    assert!(all.iter().all(|r| r.adult.is_some()));
    assert_eq!(all.iter().filter(|r| r.adult == Some(true)).count(), 3);
    // HentaiLib целиком 18+, независимо от метки тайтла.
    let h = liblib::parse_search(raw, &liblib::HENTAILIB, 100).expect("разобран");
    assert!(h.iter().all(|r| r.adult == Some(true)));
}

#[test]
fn liblib_parses_chapters_fixture() {
    let raw = include_str!("../fixtures/liblib/chapters.json");
    let chapters = liblib::parse_chapters(raw, &liblib::MANGALIB).expect("главы разобраны");
    assert_eq!(chapters.len(), 1); // Berserk Memorial — one-shot
    let ch = &chapters[0];
    assert_eq!(ch.chapter_id, "1/1");
    assert_eq!((ch.volume.as_str(), ch.number.as_str()), ("1", "1"));
    // Команда из branches[0].teams[0].name.
    assert!(!ch.team.is_empty() && ch.team != liblib::UNSIGNED_LABEL);
    // branch_id: null в фикстуре -> None («единственная ветка»).
    assert_eq!(ch.branch_id, None);
}

#[test]
fn liblib_parses_chapter_pages_fixture() {
    let raw = include_str!("../fixtures/liblib/chapter.json");
    let pages = liblib::parse_chapter_pages(raw, &liblib::MANGALIB).expect("страницы разобраны");
    assert_eq!(pages.len(), 25);
    assert_eq!(pages[0].index, 1);
    assert_eq!(
        pages[0].url_path,
        "//manga/berserk-memorial/chapters/1766671/0_CK0f.jpg"
    );
    // Абсолютный URL собирается из CDN-сервера и относительного пути.
    let url = liblib::build_image_url("https://img2.imglib.info", &pages[0].url_path);
    assert_eq!(
        url,
        "https://img2.imglib.info/manga/berserk-memorial/chapters/1766671/0_CK0f.jpg"
    );
}

#[test]
fn liblib_parses_image_servers_fixture() {
    let raw = include_str!("../fixtures/liblib/constants.json");
    let servers = liblib::parse_image_servers(raw, 1);
    // site_id=1: дубли схлопнуты, чужие site_ids (hentaicdn для 2) отброшены.
    assert!(servers.contains(&"https://img2.imglib.info".to_string()));
    assert!(!servers.iter().any(|s| s.contains("hentaicdn")));
    let unique: std::collections::HashSet<_> = servers.iter().collect();
    assert_eq!(unique.len(), servers.len());
}

// ---- Каталоги для топ-100 (Ф4), записаны 2026-07-21 ----

#[test]
fn mangalib_parses_catalog_fixture() {
    let raw = include_str!("../fixtures/liblib/catalog_top.json");
    let (entries, has_next) =
        liblib::parse_catalog(raw, &liblib::MANGALIB).expect("каталог разобран");
    assert_eq!(entries.len(), 60);
    assert!(has_next, "первая страница каталога не последняя");
    let e = &entries[0];
    assert_eq!(e.source_id, "mangalib");
    assert_eq!(e.title, "Поднятие уровня в одиночку");
    assert_eq!(e.rating_scale, 10.0);
    assert!(
        e.rating > 9.0 && e.votes > 100_000,
        "{} {}",
        e.rating,
        e.votes
    );
    assert!(e.url.contains("/ru/manga/"));
    assert!(e.cover.starts_with("https://"));
    // 18+ (D14): 33 из 60 с ageRestriction 18+, 12+/16+ — нет.
    assert_eq!(entries.iter().filter(|e| e.adult == Some(true)).count(), 33);
    assert_eq!(
        entries.iter().filter(|e| e.adult == Some(false)).count(),
        27
    );
}

#[test]
fn senkuro_parses_catalog_fixture() {
    let raw = include_str!("../fixtures/senkuro/catalog_top.json");
    let (entries, next) = senkuro::parse_catalog(raw).expect("каталог разобран");
    assert_eq!(entries.len(), 50);
    assert!(next.is_some(), "есть курсор следующей страницы");
    let e = &entries[0];
    assert_eq!(e.source_id, "senkuro");
    assert!(!e.manga_id.is_empty() && !e.title.is_empty());
    assert!(e.rating > 9.0);
    assert_eq!(e.votes, 0, "senkuro голосов не отдаёт");
    assert!(e.cover.starts_with("https://"));
}
