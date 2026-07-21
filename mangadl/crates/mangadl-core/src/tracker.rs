//! Трекер новых глав (Ф3): для каждого tracked-тайтла — get_chapters по всем
//! источникам из manga.json, diff (том, номер) с диском, автодокачка через
//! service с источника, где новых больше (логика best). Ошибка сайта — warn
//! в отчёт, обход продолжается. Планировщика здесь нет (ТЗ): интервал держит
//! оболочка, ядро отдаёт только check_*.

use std::collections::HashSet;

use serde::Serialize;

use crate::library::Library;
use crate::reader;
use crate::service::{self, JobOpts, MangaRef};
use crate::source::{ChapterInfo, MangaSource};
use crate::storage::OutputStorage;

/// Фабрика источников: реестр в Tauri, фейки в тестах.
pub type MakeSource<'a> = dyn Fn(&str) -> Option<Box<dyn MangaSource>> + Send + Sync + 'a;

/// Итог проверки одного тайтла.
#[derive(Clone, Debug, Default, Serialize)]
pub struct TrackReport {
    /// Имя папки тайтла (ключ для library_title и кабинета).
    pub dir: String,
    pub title: String,
    /// Найдено новых глав (у лучшего источника).
    pub new_chapters: usize,
    /// Из них успешно докачано.
    pub downloaded: usize,
    pub errors: Vec<String>,
}

/// Проверка и автодокачка одного тайтла по имени папки.
pub async fn check_title(
    make: &MakeSource<'_>,
    lib: &Library,
    storage: &dyn OutputStorage,
    dir: &str,
) -> TrackReport {
    let mut rep = TrackReport {
        dir: dir.to_string(),
        ..Default::default()
    };
    let Some(meta) = lib.read_meta(dir) else {
        rep.errors
            .push("нет manga.json — тайтл не привязан к источникам".into());
        return rep;
    };
    rep.title = meta.title.clone();

    let have: HashSet<String> = reader::chapter_list(&lib.title_dir(dir))
        .into_iter()
        .map(|c| c.key)
        .collect();

    // Лучший источник = максимум новых глав (тот же принцип best, что в агрегаторе).
    let mut best: Option<(Box<dyn MangaSource>, String, Vec<ChapterInfo>)> = None;
    for (source_id, manga_id) in &meta.sources {
        let Some(src) = make(source_id) else {
            rep.errors
                .push(format!("{source_id}: неизвестный источник"));
            continue;
        };
        match src.get_chapters(manga_id).await {
            Ok(chapters) => {
                let fresh: Vec<ChapterInfo> = service::unique_chapters(&chapters)
                    .into_iter()
                    .filter(|c| !have.contains(&format!("{}-{}", c.volume, c.number)))
                    .collect();
                if best.as_ref().is_none_or(|(_, _, b)| fresh.len() > b.len()) {
                    best = Some((src, manga_id.clone(), fresh));
                }
            }
            // Ошибка сайта не прерывает обход остальных источников.
            Err(e) => rep.errors.push(format!("{source_id}: {e}")),
        }
    }

    if let Some((src, manga_id, fresh)) = best {
        rep.new_chapters = fresh.len();
        if !fresh.is_empty() {
            let manga = MangaRef {
                title: &meta.title,
                manga_id: &manga_id,
                cover_url: &meta.cover_url,
            };
            // ponytail: автодокачка без CBZ и без прогресса — отчёт целиком в TrackReport.
            let dl = service::download_chapters(
                src.as_ref(),
                &manga,
                &fresh,
                storage,
                lib,
                &JobOpts::default(),
                None,
                None,
            )
            .await;
            rep.downloaded = dl.chapters_done;
            rep.errors.extend(dl.errors);
        }
    }
    rep
}

/// Обход всех tracked-тайтлов библиотеки. Ошибка тайтла/сайта — в его отчёт,
/// остальные проверяются дальше.
pub async fn check_all(
    make: &MakeSource<'_>,
    lib: &Library,
    storage: &dyn OutputStorage,
) -> Vec<TrackReport> {
    let mut out = Vec::new();
    // ponytail: последовательный обход — токен-бакет всё равно ограничивает
    // темп; параллелизм по тайтлам, если библиотека станет большой.
    for t in reader::scan(lib) {
        let tracked = lib.read_state(&t.dir).tracked.is_some_and(|tr| tr.value);
        if tracked {
            out.push(check_title(make, lib, storage, &t.dir).await);
        }
    }
    out
}
