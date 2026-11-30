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

/// Что делать с найденными новыми главами (v3, S3 §6.3). Решает правило
/// автоскачки устройства (`autodl::decide` S4).
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum TrackAction {
    /// Докачать (поведение v2).
    #[default]
    Download,
    /// Только посчитать новые главы: уведомление покажет оболочка.
    Notify,
}

/// Параметры проверки. `Default` = поведение v2: качать, все источники.
#[derive(Clone, Copy, Default)]
pub struct TrackOpts<'a> {
    pub action: TrackAction,
    /// Какие источники из manga.json опрашивать; `None` = все. Клиент v3
    /// отсекает сайты, которые уже проверяет сервер, а по подсказке сервера
    /// идёт только на тот сайт, где тот увидел новое.
    pub only: Option<&'a (dyn Fn(&str) -> bool + Sync)>,
}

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

/// Лучший источник = максимум недостающих глав (тот же принцип best, что в
/// агрегаторе). Сбой сайта — warn в errors, обход продолжается.
async fn best_fresh(
    make: &MakeSource<'_>,
    meta: &crate::library::MangaMeta,
    have: &HashSet<String>,
    only: Option<&(dyn Fn(&str) -> bool + Sync)>,
    errors: &mut Vec<String>,
) -> Option<(Box<dyn MangaSource>, String, Vec<ChapterInfo>)> {
    let mut best: Option<(Box<dyn MangaSource>, String, Vec<ChapterInfo>)> = None;
    for (source_id, manga_id) in &meta.sources {
        if only.is_some_and(|f| !f(source_id)) {
            continue;
        }
        let Some(src) = make(source_id) else {
            errors.push(format!("{source_id}: неизвестный источник"));
            continue;
        };
        match src.get_chapters(manga_id).await {
            Ok(chapters) => {
                let fresh: Vec<ChapterInfo> = service::unique_chapters(&chapters)
                    .into_iter()
                    .filter(|c| !have.contains(&c.key()))
                    .collect();
                if best.as_ref().is_none_or(|(_, _, b)| fresh.len() > b.len()) {
                    best = Some((src, manga_id.clone(), fresh));
                }
            }
            Err(e) => errors.push(format!("{source_id}: {e}")),
        }
    }
    best
}

/// Ключи глав тайтла на диске (канон-форма «том-номер»).
fn disk_keys(lib: &Library, dir: &str) -> HashSet<String> {
    reader::chapter_list(&lib.title_dir(dir))
        .into_iter()
        .map(|c| c.key)
        .collect()
}

/// Новые главы по подсказке серверного трекера (S3 §6.3): ключи, которых нет
/// на диске, без похода на сайт. Порядок подсказки сохраняется, дубли и
/// легаси-формы («1-2.0») схлопываются канонизацией.
pub fn pending_from_hint(lib: &Library, dir: &str, keys: &[String]) -> Vec<String> {
    let mut seen = disk_keys(lib, dir);
    keys.iter()
        .map(|k| crate::source::canon_key(k))
        .filter(|k| seen.insert(k.clone()))
        .collect()
}

/// Проверка одного тайтла по имени папки; докачка — если `opts.action` = Download.
pub async fn check_title(
    make: &MakeSource<'_>,
    lib: &Library,
    storage: &dyn OutputStorage,
    dir: &str,
    opts: &TrackOpts<'_>,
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

    let have = disk_keys(lib, dir);

    if let Some((src, manga_id, fresh)) =
        best_fresh(make, &meta, &have, opts.only, &mut rep.errors).await
    {
        rep.new_chapters = fresh.len();
        if !fresh.is_empty() && opts.action == TrackAction::Download {
            let manga = MangaRef {
                title: &meta.title,
                manga_id: &manga_id,
                cover_url: &meta.cover_url,
                adult: meta.adult,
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
            if dl.busy {
                // Кабинет показывает errors — так видно, почему не докачалось.
                rep.errors
                    .push("докачка отложена: тайтл сейчас качается вручную".into());
                return rep;
            }
            rep.downloaded = dl.chapters_done;
            rep.errors.extend(dl.errors);
        }
    }
    rep
}

/// Задание докачки (Ф5): главы одного тайтла с одного источника.
/// Фронт кладёт его в очередь обычной задачей download_chapters.
#[derive(Clone, Debug, Serialize)]
pub struct RestoreJob {
    pub source_id: String,
    pub manga_id: String,
    pub title: String,
    pub cover_url: String,
    pub chapters: Vec<ChapterInfo>,
}

/// План докачки недостающих глав тайтла (Ф5, решение №17): глава — с сайта
/// из chapter_sources (как на старом устройстве); manga.json без меток
/// (старый экспорт) — весь diff с best-источника. Сбой сайта — warn,
/// план строится по остальным. Ничего не скачивает.
pub async fn plan_restore(
    make: &MakeSource<'_>,
    lib: &Library,
    dir: &str,
) -> (Vec<RestoreJob>, Vec<String>) {
    let mut errors = Vec::new();
    let Some(meta) = lib.read_meta(dir) else {
        return (
            Vec::new(),
            vec![format!("{dir}: нет manga.json — докачивать нечего")],
        );
    };
    let have = disk_keys(lib, dir);

    // Недостающие главы с меткой источника, сгруппированные по сайту.
    // Ключи канонизируются: легаси-записи manga.json могли попасть на диск
    // до нормализации («1-10.0») — сверка идёт в канон-форме.
    let mut marked: std::collections::BTreeMap<&str, HashSet<String>> = Default::default();
    for (key, sid) in &meta.chapter_sources {
        let key = crate::source::canon_key(key);
        if !have.contains(&key) {
            marked.entry(sid.as_str()).or_default().insert(key);
        }
    }

    let mut jobs = Vec::new();
    if meta.chapter_sources.is_empty() {
        // Меток нет вовсе (старый manga.json) — фолбэк: best-источник.
        if let Some((src, manga_id, fresh)) =
            best_fresh(make, &meta, &have, None, &mut errors).await
        {
            if !fresh.is_empty() {
                jobs.push(RestoreJob {
                    source_id: src.id().into(),
                    manga_id,
                    title: meta.title.clone(),
                    cover_url: meta.cover_url.clone(),
                    chapters: fresh,
                });
            }
        }
        return (jobs, errors);
    }

    for (sid, keys) in marked {
        let Some(manga_id) = meta.sources.get(sid) else {
            errors.push(format!("{sid}: нет привязки manga_id в manga.json"));
            continue;
        };
        let Some(src) = make(sid) else {
            errors.push(format!("{sid}: неизвестный источник"));
            continue;
        };
        match src.get_chapters(manga_id).await {
            Ok(chapters) => {
                let selected: Vec<ChapterInfo> = service::unique_chapters(&chapters)
                    .into_iter()
                    .filter(|c| keys.contains(&c.key()))
                    .collect();
                let found: HashSet<String> = selected.iter().map(ChapterInfo::key).collect();
                for k in &keys {
                    if !found.contains(k) {
                        errors.push(format!("{sid}: глава {k} на сайте не найдена"));
                    }
                }
                if !selected.is_empty() {
                    jobs.push(RestoreJob {
                        source_id: sid.into(),
                        manga_id: manga_id.clone(),
                        title: meta.title.clone(),
                        cover_url: meta.cover_url.clone(),
                        chapters: selected,
                    });
                }
            }
            // Сбой сайта не рвёт план по остальным источникам.
            Err(e) => errors.push(format!("{sid}: {e}")),
        }
    }
    (jobs, errors)
}

/// Обход всех tracked-тайтлов библиотеки. Ошибка тайтла/сайта — в его отчёт,
/// остальные проверяются дальше.
pub async fn check_all(
    make: &MakeSource<'_>,
    lib: &Library,
    storage: &dyn OutputStorage,
    opts: &TrackOpts<'_>,
) -> Vec<TrackReport> {
    let mut out = Vec::new();
    // ponytail: последовательный обход — токен-бакет всё равно ограничивает
    // темп; параллелизм по тайтлам, если библиотека станет большой.
    // spawn_blocking: скан библиотеки + чтение state.json — блокирующий I/O.
    let scan_lib = lib.clone();
    let tracked: Vec<String> = tokio::task::spawn_blocking(move || {
        reader::scan(&scan_lib)
            .into_iter()
            .filter(|t| {
                scan_lib
                    .read_state(&t.dir)
                    .tracked
                    .is_some_and(|tr| tr.value)
            })
            .map(|t| t.dir)
            .collect()
    })
    .await
    .unwrap_or_else(|e| {
        tracing::warn!(error = %e, "скан библиотеки трекером не удался");
        Vec::new()
    });
    for dir in tracked {
        out.push(check_title(make, lib, storage, &dir, opts).await);
    }
    out
}
