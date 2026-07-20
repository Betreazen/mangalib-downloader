//! Оркестрация скачки выбранных глав — порт `service.py` на мультисорс-путь
//! (Фаза 4). Раскладка на диске как у Python: `<тайтл>/<источник>/<глава>/
//! original|converted/` + CBZ `<глава> [original|converted].cbz` рядом (DoD-3).
//! Пишет только через `OutputStorage` — Android-реализация встанет без правок.

use serde::{Deserialize, Serialize};

use crate::config;
use crate::download::{download_chapter_pages, DownloadOpts};
use crate::error::SourceError;
use crate::package::safe_name;
use crate::source::{ChapterInfo, MangaSource};
use crate::storage::OutputStorage;

/// Опции скачки с фронта (дефолты как DownloadOptions в service.py).
#[derive(Clone, Copy, Debug, Deserialize)]
#[serde(default)]
pub struct JobOpts {
    pub make_cbz_files: bool,
    pub convert: bool,
    pub skip_existing: bool,
}

impl Default for JobOpts {
    fn default() -> Self {
        Self {
            make_cbz_files: true,
            convert: true,
            skip_existing: true,
        }
    }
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
}

/// (событие, глав готово, глав всего, страниц готово, страниц всего) —
/// как ProgressFn в service.py.
pub type JobProgressFn<'a> = dyn Fn(&str, usize, usize, usize, usize) + Send + Sync + 'a;

/// Глава считается скачанной, если есть её CBZ или папка original —
/// упрощение `_already_downloaded` (трейт не умеет проверять «непустоту»).
fn already_downloaded(storage: &dyn OutputStorage, root: &str, base: &str) -> bool {
    storage.exists(&format!("{root}/{base} [original].cbz"))
        || storage.exists(&format!("{root}/{base}/original"))
}

/// Скачивает выбранные главы источника: страницы -> original/ (+converted/)
/// -> CBZ. Ошибка одной главы не прерывает остальные (как в service.py).
#[allow(clippy::too_many_arguments)]
pub async fn download_chapters(
    src: &dyn MangaSource,
    manga_title: &str,
    manga_id: &str,
    chapters: &[ChapterInfo],
    storage: &dyn OutputStorage,
    opts: &JobOpts,
    progress: Option<&JobProgressFn<'_>>,
    should_cancel: Option<&(dyn Fn() -> bool + Send + Sync)>,
) -> DownloadReport {
    let mut report = DownloadReport {
        manga_title: manga_title.to_string(),
        ..Default::default()
    };
    // Раскладка мультисорс-CLI: <out>/<safe(title)>/<source_id>/<глава>.
    let root = format!("{}/{}", safe_name(manga_title), src.id());
    report.output_dir = root.clone();

    let client = match crate::http::default_client() {
        Ok(c) => c,
        Err(e) => {
            report.errors.push(e.to_string());
            return report;
        }
    };
    let dl_opts = DownloadOpts {
        convert_quality: opts.convert.then_some(config::CONVERT_QUALITY),
        ..DownloadOpts::default()
    };
    let total = chapters.len();
    let notify = |msg: &str, i: usize, pages_done: usize, pages_total: usize| {
        if let Some(cb) = progress {
            cb(msg, i, total, pages_done, pages_total);
        }
    };

    for (idx, ch) in chapters.iter().enumerate() {
        let i = idx + 1;
        if should_cancel.is_some_and(|f| f()) {
            report.cancelled = true;
            report.errors.push("Отменено пользователем.".into());
            break;
        }
        let label = ch.label();
        let base = safe_name(&label);
        let ch_dir = format!("{root}/{base}");

        if opts.skip_existing && already_downloaded(storage, &root, &base) {
            report.chapters_skipped += 1;
            notify(&format!("↪ {label}: уже скачана, пропуск"), i, 0, 0);
            continue;
        }

        notify(&format!("📖 {label}: получаю страницы…"), idx, 0, 0);
        let outcome = async {
            let pages = src.get_pages(manga_id, ch).await?;
            let pages_total = pages.len();
            let page_progress = |done: usize, tot: usize, _msg: &str| {
                notify(&format!("⬇ {label}"), idx, done, tot);
            };
            let n = download_chapter_pages(
                &client,
                &pages,
                storage,
                &ch_dir,
                &dl_opts,
                Some(&page_progress),
            )
            .await?;
            if opts.make_cbz_files && n > 0 {
                storage
                    .make_cbz(
                        &format!("{ch_dir}/original"),
                        &format!("{root}/{base} [original].cbz"),
                    )
                    .await?;
                if opts.convert {
                    storage
                        .make_cbz(
                            &format!("{ch_dir}/converted"),
                            &format!("{root}/{base} [converted].cbz"),
                        )
                        .await?;
                }
            }
            Ok::<usize, SourceError>(pages_total)
        }
        .await;

        match outcome {
            // 0 страниц: глава скрыта/платная/недоступна, но источник не поднял
            // Locked/Unreleased — не считаем «скачанной», чтобы не было тихого
            // «готово, 0 страниц» (общий предохранитель для всех адаптеров).
            Ok(0) => {
                report.chapters_failed += 1;
                report
                    .errors
                    .push(format!("{label}: нет страниц (скрыта/платная/недоступна)"));
                notify(&format!("⚠ {label}: страниц нет"), i, 0, 0);
            }
            Ok(pages_total) => {
                report.chapters_done += 1;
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

/// Уникальные главы по (том, номер), первая встретившаяся ветка —
/// порт дедупликации из мультисорс-CLI (`cmd_download`).
pub fn unique_chapters(chapters: &[ChapterInfo]) -> Vec<ChapterInfo> {
    let mut seen = std::collections::HashSet::new();
    chapters
        .iter()
        .filter(|c| seen.insert((c.volume.clone(), c.number.clone())))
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

    #[test]
    fn job_opts_deserialize_defaults() {
        // Контракт с фронтом: {} -> все дефолты как в service.py.
        let opts: JobOpts = serde_json::from_str("{}").expect("дефолты");
        assert!(opts.make_cbz_files && opts.convert && opts.skip_existing);
        let opts: JobOpts =
            serde_json::from_str(r#"{"convert":false,"skip_existing":false}"#).expect("разбор");
        assert!(!opts.convert && !opts.skip_existing && opts.make_cbz_files);
    }
}
