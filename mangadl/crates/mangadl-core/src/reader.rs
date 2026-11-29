//! Данные для читалки: скан `Library/`, главы/страницы тайтла, детект вебтуна.
//! Тонкий слой над диском — только читает, ничего не пишет (запись — library.rs).
//! Имена папок глав — `safe_name(ChapterInfo::label())`, отсюда обратный парс
//! (том, номер) для ключа state.json `"<том>-<номер>"`.

use std::path::{Path, PathBuf};

use serde::Serialize;

use crate::library::{Library, MangaMeta};
use crate::package::IMAGE_EXTS;

/// Тайтл библиотеки для сетки UI.
#[derive(Clone, Debug, Serialize)]
pub struct LibraryTitle {
    /// Имя папки тайтла — ключ для остальных команд (library_title и т.д.).
    pub dir: String,
    /// Отображаемое имя (из manga.json, иначе имя папки).
    pub title: String,
    pub cover_url: String,
    /// Локальный фолбэк обложки: первая страница первой главы (работает офлайн).
    pub cover_page: Option<PathBuf>,
    pub chapters: usize,
    /// Метка 18+ из manga.json (D14) — для фильтра «Моё».
    pub adult: Option<bool>,
}

/// Скачанная глава тайтла (папка с ≥1 страницей).
#[derive(Clone, Debug, PartialEq, Serialize)]
pub struct ReaderChapter {
    /// Имя папки главы (человекочитаемая метка — она же).
    pub dir: String,
    /// Ключ state.json: `"<том>-<номер>"` (том пустой → `"-<номер>"`).
    pub key: String,
    pub volume: String,
    pub number: String,
    pub pages: usize,
    /// Сумма размеров страниц, байты: оценка «~M МБ» перед скачкой (S2, Q-S2-6).
    /// Считается только для одного тайтла (library_title), в скане библиотеки 0.
    pub bytes: u64,
}

fn is_image(p: &Path) -> bool {
    p.extension()
        .and_then(|e| e.to_str())
        .is_some_and(|e| IMAGE_EXTS.iter().any(|x| e.eq_ignore_ascii_case(x)))
}

/// Тип записи берём из самого листинга (`DirEntry::file_type`): на Windows он
/// приходит вместе с read_dir, а `path.is_dir()/is_file()` — stat на КАЖДУЮ
/// запись (скан библиотеки был 5.8 с вместо 0.5). Каталог-симлинк/junction
/// (тайтл, вынесенный на другой диск) разыменовываем — stat только у ссылок.
fn is_dir_entry(e: &std::fs::DirEntry) -> bool {
    e.file_type()
        .is_ok_and(|t| t.is_dir() || (t.is_symlink() && e.path().is_dir()))
}

/// Страницы — обычные файлы (пишутся загрузчиком), ссылки не разыменовываем.
fn is_file_entry(e: &std::fs::DirEntry) -> bool {
    e.file_type().is_ok_and(|t| t.is_file())
}

/// Картинки папки по алфавиту имён (страницы пишутся как NNN.jpg).
fn image_files(dir: &Path) -> Vec<PathBuf> {
    let mut files: Vec<PathBuf> = std::fs::read_dir(dir)
        .map(|rd| {
            rd.filter_map(Result::ok)
                .filter(is_file_entry)
                .map(|e| e.path())
                .filter(|p| is_image(p))
                .collect()
        })
        .unwrap_or_default();
    files.sort();
    files
}

/// Число страниц и их общий размер за один проход. ponytail: размер из
/// DirEntry::metadata — на Windows он приходит с обходом каталога, без stat.
fn image_stats(dir: &Path) -> (usize, u64) {
    let Ok(rd) = std::fs::read_dir(dir) else {
        return (0, 0);
    };
    rd.filter_map(Result::ok)
        .filter(|e| is_file_entry(e) && is_image(&e.path()))
        .fold((0, 0), |(n, b), e| {
            (n + 1, b + e.metadata().map_or(0, |m| m.len()))
        })
}

/// Обратный парс имени папки главы: "Том 1 Глава 2 — Пролог" → ("1", "2"),
/// "Глава 5" → ("", "5"), чужое имя → ("", "").
fn parse_chapter_dirname(name: &str) -> (String, String) {
    let mut rest = name;
    let mut volume = "";
    if let Some(r) = rest.strip_prefix("Том ") {
        if let Some((v, r2)) = r.split_once(' ') {
            volume = v;
            rest = r2;
        }
    }
    let number = rest
        .strip_prefix("Глава ")
        .and_then(|r| r.split_whitespace().next())
        .unwrap_or("");
    (volume.into(), number.into())
}

/// Числовое значение для сортировки; непарсибельное (в т.ч. пустой том) — в конец.
fn sort_num(s: &str) -> f64 {
    s.parse().unwrap_or(f64::MAX)
}

/// Список тайтлов библиотеки: папки под `Library/` с главами или manga.json.
pub fn scan(lib: &Library) -> Vec<LibraryTitle> {
    let Ok(rd) = std::fs::read_dir(lib.root()) else {
        return Vec::new(); // библиотеки ещё нет — пустой список, не ошибка
    };
    let mut out = Vec::new();
    for e in rd.filter_map(Result::ok) {
        if !is_dir_entry(&e) {
            continue;
        }
        let path = e.path();
        let dir = e.file_name().to_string_lossy().into_owned();
        let chapters = chapters_of(&path, false);
        let meta: Option<MangaMeta> = lib.read_meta(&dir);
        if chapters.is_empty() && meta.is_none() {
            continue; // чужая папка без глав и метаданных
        }
        let cover_page = chapters
            .first()
            .and_then(|c| image_files(&path.join(&c.dir)).into_iter().next());
        out.push(LibraryTitle {
            title: meta
                .as_ref()
                .map(|m| m.title.clone())
                .unwrap_or_else(|| dir.clone()),
            adult: meta.as_ref().and_then(|m| m.adult),
            cover_url: meta.map(|m| m.cover_url).unwrap_or_default(),
            cover_page,
            chapters: chapters.len(),
            dir,
        });
    }
    out.sort_by_key(|t| t.title.to_lowercase());
    out
}

/// Скачанные главы тайтла, отсортированные по (том, номер) числом.
/// Глава «скачана» = папка существует и содержит ≥1 страницу (инвариант ТЗ).
pub fn chapter_list(title_dir: &Path) -> Vec<ReaderChapter> {
    chapters_of(title_dir, true)
}

/// Ключи скачанных глав без подсчёта страниц — для инвентаря (S4): глава
/// есть, если в её папке ≥1 картинка; листинг папки обрывается на первой.
pub fn chapter_keys(title_dir: &Path) -> Vec<String> {
    chapters_of(title_dir, false)
        .into_iter()
        .map(|c| c.key)
        .collect()
}

/// Есть ли в папке хоть одна картинка — листинг обрывается на первой.
fn has_image(dir: &Path) -> bool {
    std::fs::read_dir(dir).is_ok_and(|rd| {
        rd.filter_map(Result::ok)
            .any(|e| is_file_entry(&e) && is_image(&e.path()))
    })
}

/// `count_pages = false` — для сетки библиотеки: нужны лишь число глав и
/// обложка, поэтому страницы не считаются (`pages` = 1 при ≥1 картинке).
fn chapters_of(title_dir: &Path, count_pages: bool) -> Vec<ReaderChapter> {
    let Ok(rd) = std::fs::read_dir(title_dir) else {
        return Vec::new();
    };
    let mut out = Vec::new();
    for e in rd.filter_map(Result::ok) {
        if !is_dir_entry(&e) {
            continue;
        }
        let path = e.path();
        let dir = e.file_name().to_string_lossy().into_owned();
        // Стейджинг прерванной скачки — не глава (см. storage::PART_SUFFIX).
        if dir.ends_with(crate::storage::PART_SUFFIX) {
            continue;
        }
        let (pages, bytes) = if count_pages {
            image_stats(&path)
        } else {
            (usize::from(has_image(&path)), 0)
        };
        if pages == 0 {
            continue;
        }
        let (volume, number) = parse_chapter_dirname(&dir);
        out.push(ReaderChapter {
            // Канон-ключ: имя папки хранит номер как отдал сайт («10.0»),
            // ключ обязан совпасть с ChapterInfo::key() любого источника.
            key: crate::source::chapter_key(&volume, &number),
            volume,
            number,
            pages,
            bytes,
            dir,
        });
    }
    out.sort_by(|a, b| {
        sort_num(&a.volume)
            .total_cmp(&sort_num(&b.volume))
            .then(sort_num(&a.number).total_cmp(&sort_num(&b.number)))
            .then(a.dir.cmp(&b.dir))
    });
    out
}

/// Абсолютные пути страниц главы (NNN.* по алфавиту).
pub fn chapter_pages(title_dir: &Path, chapter_dir: &str) -> Vec<PathBuf> {
    image_files(&title_dir.join(chapter_dir))
}

/// Детект вебтуна: медиана (высота/ширина) страниц > 2.5 → вертикальный скролл.
/// Читаются только заголовки картинок (без декода).
/// ponytail: сэмпл первых 7 страниц вместо всей главы — медиане хватает.
pub fn detect_webtoon(pages: &[PathBuf]) -> bool {
    let mut ratios: Vec<f64> = pages
        .iter()
        .take(7)
        .filter_map(|p| image::image_dimensions(p).ok())
        .filter(|&(w, _)| w > 0)
        .map(|(w, h)| f64::from(h) / f64::from(w))
        .collect();
    if ratios.is_empty() {
        return false;
    }
    ratios.sort_by(f64::total_cmp);
    ratios[ratios.len() / 2] > 2.5
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Папка главы с n псевдо-страницами (для скана содержимое не важно).
    fn mk_chapter(title_dir: &Path, name: &str, n: usize) {
        let dir = title_dir.join(name);
        std::fs::create_dir_all(&dir).unwrap();
        for i in 1..=n {
            std::fs::write(dir.join(format!("{i:03}.jpg")), b"x").unwrap();
        }
    }

    #[test]
    fn chapter_list_parses_sorts_and_skips_empty() {
        let tmp = tempfile::tempdir().unwrap();
        let t = tmp.path();
        mk_chapter(t, "Том 1 Глава 10.5 — Экстра", 3);
        mk_chapter(t, "Том 1 Глава 2 — Пролог", 2);
        mk_chapter(t, "Том 2 Глава 1", 1);
        mk_chapter(t, "Пустая глава", 0); // без страниц — не «скачана»
        std::fs::write(t.join("manga.json"), b"{}").unwrap(); // файл — не глава

        let list = chapter_list(t);
        let keys: Vec<&str> = list.iter().map(|c| c.key.as_str()).collect();
        // 2 < 10.5 числом (не строкой), том 1 раньше тома 2.
        assert_eq!(keys, vec!["1-2", "1-10.5", "2-1"]);
        assert_eq!(list[0].pages, 2);
        assert_eq!(list[0].bytes, 2, "страницы по 1 байту");
        assert_eq!(list[1].volume, "1");
        assert_eq!(list[1].number, "10.5");
    }

    #[test]
    fn staging_part_dir_is_not_a_chapter() {
        // Хвост прерванной скачки (`~part`) не должен видеться главой
        // ни читалке, ни skip-existing (он строится на этом же скане).
        let tmp = tempfile::tempdir().unwrap();
        mk_chapter(tmp.path(), "Том 1 Глава 1", 1);
        mk_chapter(tmp.path(), "Том 1 Глава 2~part", 3);
        let list = chapter_list(tmp.path());
        assert_eq!(list.len(), 1);
        assert_eq!(list[0].key, "1-1");
    }

    #[test]
    fn chapter_key_without_volume() {
        let tmp = tempfile::tempdir().unwrap();
        mk_chapter(tmp.path(), "Глава 5 — Имя", 1);
        let list = chapter_list(tmp.path());
        assert_eq!(list[0].key, "-5"); // том пустой → "-<номер>" (инвариант ТЗ)
        assert_eq!(list[0].volume, "");
    }

    #[test]
    fn chapter_pages_sorted_images_only() {
        let tmp = tempfile::tempdir().unwrap();
        mk_chapter(tmp.path(), "Глава 1", 0);
        let dir = tmp.path().join("Глава 1");
        std::fs::write(dir.join("002.png"), b"2").unwrap();
        std::fs::write(dir.join("001.jpg"), b"1").unwrap();
        std::fs::write(dir.join("notes.txt"), b"skip").unwrap();
        let pages = chapter_pages(tmp.path(), "Глава 1");
        let names: Vec<_> = pages
            .iter()
            .map(|p| p.file_name().unwrap().to_string_lossy().into_owned())
            .collect();
        assert_eq!(names, vec!["001.jpg", "002.png"]);
    }

    #[test]
    fn scan_lists_titles_with_meta_and_cover_fallback() {
        let tmp = tempfile::tempdir().unwrap();
        let lib = Library::new(tmp.path());
        lib.ensure_title("Берсерк", "mangalib", "berserk", "https://c/1.jpg", None)
            .unwrap();
        mk_chapter(&lib.title_dir("Берсерк"), "Глава 1", 2);
        // Папка-мусор без глав и manga.json — не тайтл.
        std::fs::create_dir_all(lib.root().join("thumbs")).unwrap();

        let titles = scan(&lib);
        assert_eq!(titles.len(), 1);
        let t = &titles[0];
        assert_eq!(t.title, "Берсерк");
        assert_eq!(t.chapters, 1);
        assert_eq!(t.cover_url, "https://c/1.jpg");
        assert!(t
            .cover_page
            .as_ref()
            .is_some_and(|p| p.ends_with("001.jpg")));
    }

    #[test]
    fn scan_missing_library_dir_is_empty() {
        let tmp = tempfile::tempdir().unwrap();
        assert!(scan(&Library::new(tmp.path())).is_empty());
    }

    #[test]
    fn detect_webtoon_by_median_ratio() {
        let tmp = tempfile::tempdir().unwrap();
        let save = |name: &str, w: u32, h: u32| {
            let path = tmp.path().join(name);
            image::RgbImage::new(w, h).save(&path).unwrap();
            path
        };
        // Вебтун: полосы 1:4.
        let tall = vec![save("t1.png", 100, 400), save("t2.png", 100, 420)];
        assert!(detect_webtoon(&tall));
        // Обычная манга: ~2:3.
        let normal = vec![save("n1.png", 200, 300), save("n2.png", 210, 300)];
        assert!(!detect_webtoon(&normal));
        // Нечитаемые файлы → не вебтун (без паники).
        let broken = vec![tmp.path().join("нет.jpg")];
        assert!(!detect_webtoon(&broken));
        assert!(!detect_webtoon(&[]));
    }
}
