//! Оркестрация скачки выбранных глав (мультисорс-путь).
//! Раскладка v2: `Library/<Тайтл>/<Глава>/NNN.jpg` (канонический JPEG) +
//! manga.json через `library.rs`. CBZ — опциональный экспорт (деф. выкл).
//! Страницы пишутся только через `OutputStorage`.

use serde::{Deserialize, Serialize};

use crate::download::{download_chapter_pages, DownloadOpts};
use crate::error::SourceError;
use crate::library::Library;
use crate::package::safe_name;
use crate::source::{ChapterInfo, MangaSource};
use crate::storage::OutputStorage;

/// Опции скачки с фронта. Неизвестные поля (старый `convert`) игнорируются —
/// канонизация в JPEG теперь безусловная.
#[derive(Clone, Copy, Debug, Deserialize)]
#[serde(default)]
pub struct JobOpts {
    pub make_cbz_files: bool,
    pub skip_existing: bool,
}

impl Default for JobOpts {
    fn default() -> Self {
        Self {
            make_cbz_files: false, // решение ТЗ v2 №4: CBZ по умолчанию выключен
            skip_existing: true,
        }
    }
}

/// Что качаем: идентичность тайтла для manga.json.
#[derive(Clone, Copy, Debug)]
pub struct MangaRef<'a> {
    pub title: &'a str,
    pub manga_id: &'a str,
    pub cover_url: &'a str,
    /// Метка 18+ совпадения (D14) — уходит в manga.json.
    pub adult: Option<bool>,
}

/// Итог скачки — порт DownloadReport из service.py.
#[derive(Debug, Default, Serialize)]
pub struct DownloadReport {
    pub manga_title: String,
    pub chapters_done: usize,
    pub chapters_failed: usize,
    pub chapters_locked: usize,
    pub chapters_unreleased: usize,
    pub chapters_skipped: usize,
    pub errors: Vec<String>,
    /// Папка тайтла относительно корня хранилища.
    pub output_dir: String,
    pub cancelled: bool,
    /// Остановлено «Паузой» после текущей главы (D44/Q-S2-7) — не отмена.
    pub paused: bool,
    /// Сколько глав с конца списка не начаты из-за стопа (отмена/пауза):
    /// по паузе фронт возвращает их в начало очереди.
    pub chapters_remaining: usize,
    /// Тайтл уже качается другим вызовом — ничего не сделано («отложено», не ошибка).
    /// На фронт не уходит: IPC-команда превращает это в Err.
    #[serde(skip)]
    pub busy: bool,
}

/// Ошибка в отчёте при остановке между главами.
const CANCELLED_MSG: &str = "Отменено пользователем.";

impl DownloadReport {
    /// Стоп между главами был паузой, а не отменой: остаток не теряется.
    pub fn mark_paused(&mut self) {
        self.cancelled = false;
        self.paused = true;
        self.errors.retain(|e| e != CANCELLED_MSG);
    }
}

/// (событие, глав готово, глав всего, страниц готово, страниц всего) —
/// как ProgressFn в service.py.
pub type JobProgressFn<'a> = dyn Fn(&str, usize, usize, usize, usize) + Send + Sync + 'a;

/// Тайтлы, которые качаются прямо сейчас (ключ — папка тайтла). Второй вызов
/// на тот же тайтл (ручная скачка + трекер) чистил бы чужой `~part` и
/// публиковал неполную главу. Ключ по тайтлу, а не глобальный флаг: разные
/// тайтлы друг другу не мешают (и параллельные тесты на своих tempdir тоже).
/// Ключ в нижнем регистре: на Windows/Android «Berserk» и «BERSERK» — одна
/// папка. ponytail: охрана в пределах процесса (CLI + GUI разом не защищены).
static ACTIVE_TITLES: std::sync::Mutex<std::collections::BTreeSet<String>> =
    std::sync::Mutex::new(std::collections::BTreeSet::new());

/// Ключ «библиотека занята целиком» (перенос, `library_move`): пока он в
/// ACTIVE_TITLES, скачки и удаление тайтлов получают отказ. `\0` в начале —
/// с путём папки не совпадёт.
const EXCLUSIVE: &str = "\0library-move";

/// Захват библиотеки целиком: `None`, если что-то качается прямо сейчас.
/// Пока guard жив, ручная скачка и трекер получают `busy`.
pub fn lock_library() -> Option<LibraryGuard> {
    let mut a = ACTIVE_TITLES.lock().unwrap_or_else(|e| e.into_inner());
    if !a.is_empty() {
        return None;
    }
    a.insert(EXCLUSIVE.into());
    Some(LibraryGuard {
        _inner: TitleGuard(EXCLUSIVE.into()),
    })
}

/// Guard [`lock_library`]: освобождает библиотеку при drop.
pub struct LibraryGuard {
    _inner: TitleGuard,
}

/// Drop-guard: тайтл освобождается при любом выходе, в т.ч. панике.
struct TitleGuard(String);

impl Drop for TitleGuard {
    fn drop(&mut self) {
        let mut a = ACTIVE_TITLES.lock().unwrap_or_else(|e| e.into_inner());
        a.remove(&self.0);
    }
}

/// Скачивает выбранные главы источника в `Library/<Тайтл>/<Глава>/NNN.jpg`,
/// создаёт/дополняет manga.json. Ошибка одной главы не прерывает остальные.
#[allow(clippy::too_many_arguments)]
pub async fn download_chapters(
    src: &dyn MangaSource,
    manga: &MangaRef<'_>,
    chapters: &[ChapterInfo],
    storage: &dyn OutputStorage,
    library: &Library,
    opts: &JobOpts,
    progress: Option<&JobProgressFn<'_>>,
    should_cancel: Option<&(dyn Fn() -> bool + Send + Sync)>,
) -> DownloadReport {
    let mut report = DownloadReport {
        manga_title: manga.title.to_string(),
        ..Default::default()
    };
    // ponytail: storage и library смотрят на один корень — storage качает
    // страницы (SAF-абстракция), library владеет метаданными (обычная ФС).
    let root = format!("Library/{}", safe_name(manga.title));
    report.output_dir = root.clone();
    let _guard = {
        let key = library
            .title_dir(manga.title)
            .to_string_lossy()
            .to_lowercase();
        let mut a = ACTIVE_TITLES.lock().unwrap_or_else(|e| e.into_inner());
        if a.contains(EXCLUSIVE) || !a.insert(key.clone()) {
            report.busy = true;
            return report;
        }
        TitleGuard(key)
    };

    if let Err(e) = library.ensure_title(
        manga.title,
        src.id(),
        manga.manga_id,
        manga.cover_url,
        manga.adult,
    ) {
        report.errors.push(format!("manga.json: {e}"));
        return report; // библиотека недоступна на запись — качать некуда
    }

    let client = match crate::http::default_client() {
        Ok(c) => c,
        Err(e) => {
            report.errors.push(e.to_string());
            return report;
        }
    };
    let dl_opts = DownloadOpts::default();
    // Один лимитер на весь джоб: пере-создание на каждую главу сбрасывало
    // burst-запас — на тайтле из коротких глав лимит вежливости не держался.
    let limiter = crate::http::rate_limiter(dl_opts.rate_rps);
    let total = chapters.len();
    let notify = |msg: &str, i: usize, pages_done: usize, pages_total: usize| {
        if let Some(cb) = progress {
            cb(msg, i, total, pages_done, pages_total);
        }
    };

    // «Скачана» = по ключу (том, номер), не по имени папки: другой источник
    // зовёт ту же главу иначе («Клейм» vs «Клеймо») — без этого плодятся дубли.
    // ponytail: если дубли уже есть, карта помнит один — force-перекачка
    // чистит его, второй остаётся до ручного удаления.
    // spawn_blocking: скан большой библиотеки — блокирующий I/O.
    let title_dir = library.title_dir(manga.title);
    let existing: std::collections::HashMap<String, String> =
        tokio::task::spawn_blocking(move || {
            crate::reader::chapter_list(&title_dir)
                .into_iter()
                .map(|c| (c.key, c.dir))
                .collect()
        })
        .await
        .unwrap_or_else(|e| {
            // Скан не удался — считаем, что скачанных нет: безопасная сторона
            // (лишняя перекачка, а не ложный «пропуск»).
            tracing::warn!(error = %e, "скан скачанных глав не удался");
            Default::default()
        });

    for (idx, ch) in chapters.iter().enumerate() {
        let i = idx + 1;
        if should_cancel.is_some_and(|f| f()) {
            // Флаг смотрим только между главами: идущая глава докачивается.
            report.cancelled = true;
            report.chapters_remaining = total - idx;
            report.errors.push(CANCELLED_MSG.into());
            break;
        }
        let label = ch.label();
        let base = safe_name(&label);
        let ch_dir = format!("{root}/{base}");
        let key = ch.key();
        // Стейджинг: страницы качаются в `~part`-папку, финальное имя даёт
        // rename целиком скачанной главы. Иначе крэш/обрыв посреди главы
        // оставлял полупустую папку, а skip-existing навсегда считал её готовой.
        let part_dir = format!("{ch_dir}{}", crate::storage::PART_SUFFIX);

        // Папка с точно таким именем ИЛИ та же (том, номер) под другим именем.
        let existing_dir = if storage.exists(&ch_dir) {
            Some(base.clone())
        } else {
            existing.get(&key).cloned()
        };
        if existing_dir.is_some() && opts.skip_existing {
            report.chapters_skipped += 1;
            notify(&format!("↪ {label}: уже скачана, пропуск"), i, 0, 0);
            continue;
        }
        // Форс-перекачка (D65 п.7): старая папка главы (возможно, с другим
        // именем) заменяется только после того, как новая скачана целиком.
        let old_dir = existing_dir.map(|d| format!("{root}/{d}"));
        // Хвост прерванной скачки: докачки страниц нет, стейджинг чистим целиком.
        if let Err(e) = storage.remove_dir(&part_dir).await {
            report.chapters_failed += 1;
            report
                .errors
                .push(format!("{label}: не очистить стейджинг: {e}"));
            continue;
        }

        notify(&format!("📖 {label}: получаю страницы…"), idx, 0, 0);
        let outcome = async {
            let pages = src.get_pages(manga.manga_id, ch).await?;
            let pages_total = pages.len();
            let page_progress = |done: usize, tot: usize, _msg: &str| {
                notify(&format!("⬇ {label}"), idx, done, tot);
            };
            let n = download_chapter_pages(
                &client,
                &pages,
                storage,
                &part_dir,
                &dl_opts,
                &limiter,
                Some(&page_progress),
            )
            .await?;
            match &old_dir {
                Some(old) => replace_dir(storage, old, &part_dir, &ch_dir).await?,
                None => storage.rename_dir(&part_dir, &ch_dir).await?,
            }
            if opts.make_cbz_files && n > 0 {
                storage
                    .make_cbz(&ch_dir, &format!("{root}/{base}.cbz"))
                    .await?;
            }
            Ok::<usize, SourceError>(pages_total)
        }
        .await;
        if outcome.is_err() {
            // Мусор неудачной главы не копим; сбой уборки не меняет итог главы.
            if let Err(e) = storage.remove_dir(&part_dir).await {
                tracing::warn!(part_dir, error = %e, "стейджинг главы не убран");
            }
        }

        match outcome {
            // Страховка «0 страниц ≠ готово». Сегодня сюда не попасть:
            // download_chapter_pages при 0 сохранённых всегда возвращает Err
            // (закреплено тестом empty_page_list_errors) — ветка на случай
            // будущего пути, где Ok(0) станет достижим.
            Ok(0) => {
                report.chapters_failed += 1;
                report
                    .errors
                    .push(format!("{label}: нет страниц (скрыта/платная/недоступна)"));
                notify(&format!("⚠ {label}: страниц нет"), i, 0, 0);
            }
            Ok(pages_total) => {
                report.chapters_done += 1;
                // Источник главы — в manga.json (тот же ключ, что у state.json);
                // сбой записи не портит скачанную главу, только warn.
                if let Err(e) = library.record_chapter_source(manga.title, &key, src.id()) {
                    tracing::warn!(chapter = %key, error = %e, "не записан источник главы");
                }
                notify(&format!("✅ {label} готова"), i, pages_total, pages_total);
            }
            Err(SourceError::Unreleased(_)) => {
                report.chapters_unreleased += 1;
                report.errors.push(format!("{label}: ⏰ ещё не вышла"));
                notify(&format!("⏰ {label}: ещё не вышла"), i, 0, 0);
            }
            Err(SourceError::Locked(_)) => {
                report.chapters_locked += 1;
                report.errors.push(format!("{label}: 🔒 платная глава"));
                notify(&format!("🔒 {label}: платная (ранний доступ)"), i, 0, 0);
            }
            Err(e) => {
                report.chapters_failed += 1;
                report.errors.push(format!("{label}: {e}"));
                notify(&format!("❌ {label}: {e}"), i, 0, 0);
            }
        }
    }
    report
}

/// Замена главы при перекачке: старая папка уходит в `<имя>~old~part` (скан
/// читалки её не видит), скачанная встаёт на место, старая удаляется. Сбой
/// публикации возвращает старую на место — глава не пропадает.
async fn replace_dir(
    storage: &dyn OutputStorage,
    old: &str,
    part: &str,
    dst: &str,
) -> Result<(), SourceError> {
    let backup = format!("{old}~old{}", crate::storage::PART_SUFFIX);
    storage.remove_dir(&backup).await?;
    storage.rename_dir(old, &backup).await?;
    if let Err(e) = storage.rename_dir(part, dst).await {
        if let Err(back) = storage.rename_dir(&backup, old).await {
            tracing::warn!(old, error = %back, "старая глава не вернулась на место");
        }
        return Err(e);
    }
    if let Err(e) = storage.remove_dir(&backup).await {
        tracing::warn!(backup, error = %e, "копия старой главы не убрана");
    }
    Ok(())
}

/// Удаление тайтла с диска (D65 п.3): папка `Library/<dir>` целиком. Только
/// прямой потомок `Library/` (не `..`, не абсолютный путь, не симлинк или
/// junction наружу) и не пока этот тайтл качается (ручная скачка или трекер).
/// Блокирующий I/O — звать из spawn_blocking.
pub fn delete_title(library: &Library, dir: &str) -> std::io::Result<()> {
    use std::io::{Error, ErrorKind};
    use std::path::{Component, Path};
    let bad = || {
        Error::new(
            ErrorKind::InvalidInput,
            format!("недопустимая папка тайтла: {dir}"),
        )
    };
    let mut parts = Path::new(dir).components();
    if !matches!(
        (parts.next(), parts.next()),
        (Some(Component::Normal(_)), None)
    ) {
        return Err(bad());
    }
    let path = library.root().join(dir);
    // symlink_metadata не идёт по ссылке: у симлинка и junction is_dir() = false.
    if !std::fs::symlink_metadata(&path)?.is_dir() {
        return Err(bad());
    }
    let root = std::fs::canonicalize(library.root())?;
    if std::fs::canonicalize(&path)?.parent() != Some(root.as_path()) {
        return Err(bad());
    }
    // Тот же ключ, что у download_chapters: папка тайтла в нижнем регистре.
    // Гард держится до конца удаления — скачка этого тайтла не стартует.
    let key = path.to_string_lossy().to_lowercase();
    let _guard = {
        let mut a = ACTIVE_TITLES.lock().unwrap_or_else(|e| e.into_inner());
        if a.contains(EXCLUSIVE) || !a.insert(key.clone()) {
            return Err(Error::new(
                ErrorKind::ResourceBusy,
                "Тайтл сейчас скачивается — дождитесь конца или отмените.",
            ));
        }
        TitleGuard(key)
    };
    std::fs::remove_dir_all(&path)
}

/// Уникальные главы по (том, номер), первая встретившаяся ветка —
/// порт дедупликации из мультисорс-CLI (`cmd_download`).
/// Ключ канонизирован: «10» и «10.0» из смешанной выдачи — одна глава.
pub fn unique_chapters(chapters: &[ChapterInfo]) -> Vec<ChapterInfo> {
    let mut seen = std::collections::HashSet::new();
    chapters
        .iter()
        .filter(|c| seen.insert(c.key()))
        .cloned()
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn unique_chapters_keeps_first_branch() {
        let ch = |num: &str, branch: &str| ChapterInfo {
            chapter_id: format!("{num}/{branch}"),
            number: num.into(),
            branch_id: Some(branch.into()),
            ..Default::default()
        };
        let uniq = unique_chapters(&[ch("1", "a"), ch("1", "b"), ch("2", "b")]);
        assert_eq!(uniq.len(), 2);
        assert_eq!(uniq[0].branch_id.as_deref(), Some("a"));
        assert_eq!(uniq[1].number, "2");
    }

    fn lib_with_title() -> (tempfile::TempDir, Library) {
        let tmp = tempfile::tempdir().unwrap();
        let lib = Library::new(tmp.path());
        lib.ensure_title("Берсерк", "mangalib", "1", "", None)
            .unwrap();
        std::fs::create_dir_all(lib.title_dir("Берсерк").join("Том 1 Глава 1")).unwrap();
        (tmp, lib)
    }

    #[test]
    fn delete_title_removes_folder_inside_library() {
        let (_tmp, lib) = lib_with_title();
        delete_title(&lib, "Берсерк").expect("удаляется");
        assert!(!lib.title_dir("Берсерк").exists());
        assert!(lib.root().exists(), "сама Library/ остаётся");
    }

    #[test]
    fn delete_title_rejects_escape_and_absolute_paths() {
        let (tmp, lib) = lib_with_title();
        let outside = tmp.path().join("outside");
        std::fs::create_dir_all(&outside).unwrap();
        for dir in [
            "..",
            "../outside",
            "Берсерк/..",
            "",
            ".",
            "Берсерк/Том 1 Глава 1",
        ] {
            let e = delete_title(&lib, dir).expect_err(dir);
            assert_eq!(e.kind(), std::io::ErrorKind::InvalidInput, "{dir}");
        }
        let abs = outside.display().to_string();
        assert_eq!(
            delete_title(&lib, &abs).unwrap_err().kind(),
            std::io::ErrorKind::InvalidInput
        );
        assert!(outside.exists() && lib.title_dir("Берсерк").exists());
    }

    #[test]
    fn delete_title_refused_while_title_downloads() {
        let (_tmp, lib) = lib_with_title();
        let key = lib.title_dir("Берсерк").to_string_lossy().to_lowercase();
        ACTIVE_TITLES.lock().unwrap().insert(key.clone());
        let r = delete_title(&lib, "Берсерк");
        ACTIVE_TITLES.lock().unwrap().remove(&key);
        assert_eq!(r.unwrap_err().kind(), std::io::ErrorKind::ResourceBusy);
        assert!(lib.title_dir("Берсерк").exists());
        delete_title(&lib, "Берсерк").expect("после скачки — можно");
    }

    #[test]
    fn job_opts_deserialize_defaults() {
        // Контракт с фронтом: {} -> CBZ выкл (ТЗ v2 №4), skip-existing вкл;
        // старое поле convert игнорируется без ошибки.
        let opts: JobOpts = serde_json::from_str("{}").expect("дефолты");
        assert!(!opts.make_cbz_files && opts.skip_existing);
        let opts: JobOpts = serde_json::from_str(
            r#"{"make_cbz_files":true,"convert":false,"skip_existing":false}"#,
        )
        .expect("разбор");
        assert!(opts.make_cbz_files && !opts.skip_existing);
    }
}
