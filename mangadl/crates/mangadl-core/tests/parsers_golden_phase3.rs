//! AC-3: golden-фикстуры адаптеров Фазы 3 (TESTING §4) — офлайн-парсер-тесты.
//! remanga/inkstory/mangahub/shikimori записаны с живых API 2026-07-18
//! («Берсерк»-семейство). mangadex из этой сети отдаёт гео-заглушку
//! (потому и unverified) — его фикстуры синтетические, по спецификации API v5.

use mangadl_core::sources::{inkstory, mangadex, mangahub, remanga, shikimori};

// ---- ReManga (JSON, «berserk_of_gluttony_», ветка 84 ReBots) ----

#[test]
fn remanga_parses_search_fixture() {
    let raw = include_str!("../fixtures/remanga/search.json");
    let out = remanga::parse_search(raw, 10).expect("поиск разобран");
    assert!(!out.is_empty());
    let first = &out[0];
    assert_eq!(first.source_id, "remanga");
    assert_eq!(first.manga_id, "ripple-berserkr");
    assert_eq!(first.title, "Reapl: Берсерк"); // main_name приоритетнее
    assert_eq!(first.alt_titles, vec!["Ripple: Berserkеr"]);
    assert_eq!(first.url, "https://remanga.org/manga/ripple-berserkr");
    assert!(first.cover.starts_with("https://remanga.org/media/"));
    assert_eq!(first.chapters_count, Some(50));
    // limit срезает хвост.
    assert_eq!(remanga::parse_search(raw, 3).expect("разобран").len(), 3);
}

#[test]
fn remanga_parses_branches_fixture() {
    let raw = include_str!("../fixtures/remanga/title.json");
    let branches = remanga::parse_branches(raw).expect("ветки разобраны");
    assert_eq!(branches.len(), 1);
    assert_eq!(branches[0], (84, "ReBots".to_string()));
}

#[test]
fn remanga_parses_chapters_page_fixture() {
    let raw = include_str!("../fixtures/remanga/chapters.json");
    let chapters = remanga::parse_chapters_page(raw, "ReBots", 84).expect("главы разобраны");
    assert_eq!(chapters.len(), 91);
    let first = &chapters[0];
    assert_eq!(first.chapter_id, "1021124");
    assert_eq!((first.volume.as_str(), first.number.as_str()), ("10", "66"));
    assert_eq!(first.team, "ReBots");
    assert_eq!(first.branch_id.as_deref(), Some("84"));
}

#[test]
fn remanga_parses_pages_fixture() {
    // pages в фикстуре — список списков (развороты) -> плоский список.
    let raw = include_str!("../fixtures/remanga/chapter_pages.json");
    let pages = remanga::parse_pages(raw).expect("страницы разобраны");
    assert_eq!(pages.len(), 13);
    assert_eq!(pages[0].index, 1);
    assert_eq!(
        pages[0].url,
        "https://img3.reimg2.org/images/136/5006/1_re.jpg"
    );
    assert_eq!(pages[0].headers["Referer"], "https://remanga.org/");
}

// ---- InkStory (JSON v2, «Берсерк», 2 ветки) ----

#[test]
fn inkstory_parses_books_fixture() {
    let raw = include_str!("../fixtures/inkstory/books.json");
    let out = inkstory::parse_search(raw, 10).expect("поиск разобран");
    assert_eq!(out.len(), 10); // limit из 15 найденных
    let first = &out[0];
    assert_eq!(first.source_id, "inkstory");
    assert_eq!(first.manga_id, "berserk");
    assert_eq!(first.title, "Берсерк"); // name.ru приоритетнее
    assert_eq!(first.url, "https://inkstory.net/book/berserk");
    assert_eq!(
        first.extra["book_uuid"],
        "219f031e-34f8-47d8-8c50-b0f5c5b39812"
    );
}

#[test]
fn inkstory_parses_branches_and_chapters_fixtures() {
    let branches_raw = include_str!("../fixtures/inkstory/branches.json");
    let team_by_branch = inkstory::parse_branches(branches_raw).expect("ветки разобраны");
    assert_eq!(team_by_branch.len(), 2);
    assert!(team_by_branch
        .iter()
        .any(|(id, team)| id == "eee8216b-2042-426d-aac3-55b11de06b39"
            && team == "Outcasts Translate"));

    let chapters_raw = include_str!("../fixtures/inkstory/chapters.json");
    let chapters = inkstory::parse_chapters(chapters_raw, &team_by_branch).expect("главы");
    assert_eq!(chapters.len(), 404);
    let first = &chapters[0];
    assert_eq!(first.chapter_id, "fd37cee8-a69a-44ae-880c-b2b7b3a74eed");
    // volume 43.0 -> "43", number 386.0 -> "386" (порт str(int(...))/_num).
    assert_eq!(
        (first.volume.as_str(), first.number.as_str()),
        ("43", "386")
    );
    assert_eq!(first.team, "Outcasts Translate");
    assert_eq!(
        first.branch_id.as_deref(),
        Some("eee8216b-2042-426d-aac3-55b11de06b39")
    );
}

#[test]
fn inkstory_parses_chapter_pages_fixture() {
    let raw = include_str!("../fixtures/inkstory/chapter.json");
    let pages = inkstory::parse_pages(raw).expect("страницы разобраны");
    assert_eq!(pages.len(), 24);
    // index с сайта 0-базный -> нумерация с 1.
    assert_eq!(pages[0].index, 1);
    assert!(pages[0].url.starts_with("https://"));
}

// ---- MangaHub (HTML-подсказки поиска; главы сайт увёл в JS — см. модуль) ----

#[test]
fn mangahub_parses_suggestions_fixture() {
    let raw = include_str!("../fixtures/mangahub/suggestions.html");
    let out = mangahub::parse_search(raw, 10);
    assert!(!out.is_empty());
    let first = &out[0];
    assert_eq!(first.source_id, "mangahub");
    assert_eq!(first.manga_id, "berserk");
    assert!(first.title.contains("Берсерк"));
    assert_eq!(first.url, "https://mangahub.ru/title/berserk");
    // Слаги уникальны (дедупликация как в Python seen-set).
    let mut slugs: Vec<&str> = out.iter().map(|r| r.manga_id.as_str()).collect();
    slugs.sort_unstable();
    slugs.dedup();
    assert_eq!(slugs.len(), out.len());
}

// ---- Shikimori (meta-only, «Берсерк» id=2) ----

#[test]
fn shikimori_parses_search_fixture() {
    let raw = include_str!("../fixtures/shikimori/search.json");
    let out = shikimori::parse_search(raw, 5).expect("поиск разобран");
    assert!(!out.is_empty());
    let first = &out[0];
    assert_eq!(first.source_id, "shikimori");
    assert_eq!(first.manga_id, "2");
    assert_eq!(first.title, "Берсерк"); // russian приоритетнее name
    assert_eq!(first.alt_titles, vec!["Berserk"]);
    assert_eq!(first.url, "https://shikimori.one/mangas/2-berserk");
    assert!(first
        .cover
        .starts_with("https://shikimori.one/system/mangas/"));
    // chapters=0 (онгоинг) -> None, как `or None` в Python.
    assert_eq!(first.chapters_count, None);
}

// ---- MangaDex (синтетика по API v5 — сеть отдаёт гео-заглушку) ----

#[test]
fn mangadex_parses_search_fixture() {
    let raw = include_str!("../fixtures/mangadex/search.json");
    let out = mangadex::parse_search(raw, 5).expect("поиск разобран");
    assert_eq!(out.len(), 2);
    assert_eq!(out[0].manga_id, "801513ba-a712-498c-8f57-cae55b38cc92");
    // title.en приоритетнее; альтернативы — первые значения altTitles,
    // пустые пропущены, не больше 5.
    assert_eq!(out[0].title, "Berserk");
    assert_eq!(out[0].alt_titles.len(), 5);
    assert_eq!(out[0].alt_titles[0], "ベルセルク");
    assert_eq!(
        out[0].url,
        "https://mangadex.org/title/801513ba-a712-498c-8f57-cae55b38cc92"
    );
    // Без title.en берётся первое название (порядок ключей JSON сохранён).
    assert_eq!(out[1].title, "Kenpuu Denki Berserk");
}

#[test]
fn mangadex_parses_feed_fixture() {
    let raw = include_str!("../fixtures/mangadex/feed.json");
    let chapters = mangadex::parse_feed(raw).expect("фид разобран");
    assert_eq!(chapters.len(), 2);
    let first = &chapters[0];
    assert_eq!((first.volume.as_str(), first.number.as_str()), ("1", "1"));
    assert_eq!(first.name, "The Black Swordsman");
    assert_eq!(first.team, "Evil Genius"); // из relationships scanlation_group
    assert_eq!(first.branch_id.as_deref(), Some("en"));
    // null-поля -> пустые строки, глава без группы -> team "".
    let second = &chapters[1];
    assert_eq!((second.volume.as_str(), second.name.as_str()), ("", ""));
    assert_eq!(second.team, "");
    assert_eq!(second.branch_id.as_deref(), Some("ru"));
}

#[test]
fn mangadex_parses_at_home_fixture() {
    let raw = include_str!("../fixtures/mangadex/at_home.json");
    let pages = mangadex::parse_at_home(raw).expect("страницы разобраны");
    assert_eq!(pages.len(), 3);
    assert_eq!(pages[0].index, 1);
    assert_eq!(
        pages[0].url,
        "https://uploads.mangadex.org/data/3303dd03ac8d27452cce3f2a882e94b2/1-abc.png"
    );
}

#[test]
fn mangadex_geo_stub_html_is_parse_error() {
    // Реальный ответ из этой сети — HTML вместо JSON: должен стать Parse-ошибкой.
    let err = mangadex::parse_search("<!doctype html><html></html>", 5).expect_err("не JSON");
    assert!(err.to_string().contains("MangaDex"));
}
