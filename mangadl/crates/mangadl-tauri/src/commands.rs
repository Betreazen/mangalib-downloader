//! IPC-команды основного UI — тонкие обёртки над
//! ядром. Прогресс скачки — событие `download://progress`. Формы JSON
//! проверяют IPC-контракт-тесты. Команды pub в модуле (не в корне крейта —
//! грабля E0255 не срабатывает), регистрация — в `run()`.

use std::sync::atomic::{AtomicBool, Ordering};

use mangadl_core::aggregator::{AggregatedTitle, Aggregator, SourceFailure};
use mangadl_core::{
    reader, registry, service, tokens, ChapterInfo, FsStorage, Library, MangaMeta, TitleState,
};
use serde::Serialize;
use tauri::{Emitter, Manager};
// Выбор папки диалогом — только desktop (на Android произвольная папка недоступна).
#[cfg(desktop)]
use tauri_plugin_dialog::DialogExt;

/// Ошибка одного источника — как `on_error` в Python-CLI, но именованная
/// (фронту удобнее объекта-кортежа).
#[derive(Serialize)]
pub struct SourceFailureIpc {
    pub source_id: String,
    pub message: String,
}

impl From<SourceFailure> for SourceFailureIpc {
    fn from((source_id, message): SourceFailure) -> Self {
        Self { source_id, message }
    }
}

#[derive(Serialize)]
pub struct SearchResponse {
    pub titles: Vec<AggregatedTitle>,
    pub errors: Vec<SourceFailureIpc>,
}

#[derive(Serialize)]
pub struct EnrichResponse {
    pub title: AggregatedTitle,
    pub errors: Vec<SourceFailureIpc>,
}

/// Payload события `download://progress` — форма из service.py ProgressFn.
#[derive(Clone, Serialize)]
pub struct ProgressEvent {
    pub message: String,
    pub chapters_done: usize,
    pub chapters_total: usize,
    pub pages_done: usize,
    pub pages_total: usize,
}

/// Флаг отмены текущей скачки (одна активная скачка на приложение).
static CANCEL: AtomicBool = AtomicBool::new(false);

pub async fn search_all_data(query: &str, source_ids: Option<Vec<String>>) -> SearchResponse {
    let agg = Aggregator::new(None);
    let (mut titles, errors) = agg.search_all(query, source_ids.as_deref(), 5).await;
    // Как в CLI: группы с наибольшим числом сайтов — сверху.
    titles.sort_by_key(|t| std::cmp::Reverse(t.matches.len()));
    SearchResponse {
        titles,
        errors: errors.into_iter().map(Into::into).collect(),
    }
}

pub async fn enrich_title_data(mut title: AggregatedTitle) -> EnrichResponse {
    let agg = Aggregator::new(None);
    let errors = agg.enrich_counts(&mut title).await;
    EnrichResponse {
        title,
        errors: errors.into_iter().map(Into::into).collect(),
    }
}

pub async fn get_chapters_data(
    source_id: &str,
    manga_id: &str,
) -> Result<Vec<ChapterInfo>, String> {
    let token = tokens::load_tokens().get(source_id).cloned();
    let src = registry::create_source(source_id, token)
        .ok_or_else(|| format!("Неизвестный источник: {source_id}"))?;
    src.get_chapters(manga_id).await.map_err(|e| e.to_string())
}

#[tauri::command]
pub async fn search_all(query: String, source_ids: Option<Vec<String>>) -> SearchResponse {
    tracing::debug!(ipc = "search_all", query, "IPC-команда");
    search_all_data(&query, source_ids).await
}

#[tauri::command]
pub async fn enrich_title(title: AggregatedTitle) -> EnrichResponse {
    tracing::debug!(ipc = "enrich_title", title = %title.key_title, "IPC-команда");
    enrich_title_data(title).await
}

#[tauri::command]
pub async fn get_chapters(source_id: String, manga_id: String) -> Result<Vec<ChapterInfo>, String> {
    tracing::debug!(ipc = "get_chapters", source_id, manga_id, "IPC-команда");
    get_chapters_data(&source_id, &manga_id).await
}

/// Скачка выбранных глав: события прогресса + итоговый отчёт.
/// Аргументы диктует IPC-форма фронта (Tauri-команда, а не библиотечный API).
#[allow(clippy::too_many_arguments)]
#[tauri::command]
pub async fn download_chapters(
    app: tauri::AppHandle,
    source_id: String,
    manga_id: String,
    manga_title: String,
    cover: Option<String>,
    chapters: Vec<ChapterInfo>,
    output_root: String,
    opts: service::JobOpts,
) -> Result<service::DownloadReport, String> {
    tracing::debug!(
        ipc = "download_chapters",
        source_id,
        manga_title,
        chapters = chapters.len(),
        "IPC-команда"
    );
    let token = tokens::load_tokens().get(&source_id).cloned();
    let src = registry::create_source(&source_id, token)
        .ok_or_else(|| format!("Неизвестный источник: {source_id}"))?;
    CANCEL.store(false, Ordering::Relaxed);

    let storage = FsStorage::new(&output_root);
    let library = Library::new(&output_root);
    let progress = |msg: &str, ch: usize, ch_total: usize, p: usize, p_total: usize| {
        // Потерянное событие не должно ронять скачку.
        let _ = app.emit(
            "download://progress",
            ProgressEvent {
                message: msg.to_string(),
                chapters_done: ch,
                chapters_total: ch_total,
                pages_done: p,
                pages_total: p_total,
            },
        );
    };
    let cancelled = || CANCEL.load(Ordering::Relaxed);
    let manga = service::MangaRef {
        title: &manga_title,
        manga_id: &manga_id,
        cover_url: cover.as_deref().unwrap_or(""),
    };
    Ok(service::download_chapters(
        src.as_ref(),
        &manga,
        &chapters,
        &storage,
        &library,
        &opts,
        Some(&progress),
        Some(&cancelled),
    )
    .await)
}

#[tauri::command]
pub fn cancel_download() {
    tracing::debug!(ipc = "cancel_download", "IPC-команда");
    CANCEL.store(true, Ordering::Relaxed);
}

/// Источники, для которых сохранён токен (сами токены фронту не отдаём).
#[tauri::command]
pub fn list_tokens() -> Vec<String> {
    tracing::debug!(ipc = "list_tokens", "IPC-команда");
    let mut ids: Vec<String> = tokens::load_tokens().into_keys().collect();
    ids.sort();
    ids
}

#[tauri::command]
pub fn save_token(source_id: String, token: String) -> Result<(), String> {
    // Значение токена НЕ логируем — только source_id (security-правило).
    tracing::debug!(ipc = "save_token", source_id, "IPC-команда");
    tokens::save_token(&source_id, &token).map_err(|e| e.to_string())
}

#[tauri::command]
pub fn clear_token(source_id: String) -> Result<(), String> {
    tracing::debug!(ipc = "clear_token", source_id, "IPC-команда");
    tokens::clear_token(&source_id).map_err(|e| e.to_string())
}

// ---------- Библиотека / читалка (Ф2) ----------

/// Имена папок приходят от фронта — не даём выйти за пределы Library/.
fn safe_component(name: &str) -> Result<(), String> {
    if name.is_empty() || name.contains(['/', '\\']) || name.contains("..") {
        return Err(format!("недопустимое имя: {name}"));
    }
    Ok(())
}

/// Открывает asset-scope на `Library/` (и только на неё): страницы читалки
/// грузятся через convertFileSrc — стриминг с диска без IPC-base64.
fn allow_library_assets(app: &tauri::AppHandle, lib: &Library) {
    if let Err(e) = app.asset_protocol_scope().allow_directory(lib.root(), true) {
        tracing::warn!(error = %e, "asset-scope на Library/ не открылся");
    }
}

/// Карточка тайтла: метаданные + состояние + скачанные главы.
#[derive(Serialize)]
pub struct LibraryTitleDetail {
    pub meta: Option<MangaMeta>,
    pub state: TitleState,
    pub chapters: Vec<reader::ReaderChapter>,
}

/// Страницы главы для читалки.
#[derive(Serialize)]
pub struct ReaderPages {
    /// Абсолютные пути; фронт конвертит convertFileSrc.
    pub pages: Vec<String>,
    /// Детект вебтуна → режим вертикального скролла по умолчанию.
    pub webtoon: bool,
}

#[tauri::command]
pub async fn library_list(app: tauri::AppHandle, output_root: String) -> Vec<reader::LibraryTitle> {
    tracing::debug!(ipc = "library_list", "IPC-команда");
    let lib = Library::new(&output_root);
    allow_library_assets(&app, &lib);
    reader::scan(&lib)
}

#[tauri::command]
pub async fn library_title(
    app: tauri::AppHandle,
    output_root: String,
    dir: String,
) -> Result<LibraryTitleDetail, String> {
    tracing::debug!(ipc = "library_title", dir, "IPC-команда");
    safe_component(&dir)?;
    let lib = Library::new(&output_root);
    allow_library_assets(&app, &lib);
    Ok(LibraryTitleDetail {
        meta: lib.read_meta(&dir),
        state: lib.read_state(&dir),
        chapters: reader::chapter_list(&lib.title_dir(&dir)),
    })
}

#[tauri::command]
pub async fn reader_pages(
    output_root: String,
    dir: String,
    chapter_dir: String,
) -> Result<ReaderPages, String> {
    tracing::debug!(ipc = "reader_pages", dir, chapter_dir, "IPC-команда");
    safe_component(&dir)?;
    safe_component(&chapter_dir)?;
    let lib = Library::new(&output_root);
    let pages = reader::chapter_pages(&lib.title_dir(&dir), &chapter_dir);
    let webtoon = reader::detect_webtoon(&pages);
    Ok(ReaderPages {
        pages: pages.iter().map(|p| p.display().to_string()).collect(),
        webtoon,
    })
}

#[tauri::command]
pub fn state_get(output_root: String, dir: String) -> Result<TitleState, String> {
    tracing::debug!(ipc = "state_get", dir, "IPC-команда");
    safe_component(&dir)?;
    Ok(Library::new(&output_root).read_state(&dir))
}

/// Патч состояния: merge с диском по updated_at (unix-секунды ставит фронт),
/// атомарная запись; возвращает итоговое состояние.
#[tauri::command]
pub fn state_patch(
    output_root: String,
    dir: String,
    patch: TitleState,
) -> Result<TitleState, String> {
    tracing::debug!(ipc = "state_patch", dir, "IPC-команда");
    safe_component(&dir)?;
    Library::new(&output_root)
        .write_state(&dir, &patch)
        .map_err(|e| e.to_string())
}

#[tauri::command]
pub fn remove_bookmark(
    output_root: String,
    dir: String,
    key: String,
) -> Result<TitleState, String> {
    tracing::debug!(ipc = "remove_bookmark", dir, key, "IPC-команда");
    safe_component(&dir)?;
    Library::new(&output_root)
        .remove_bookmark(&dir, &key)
        .map_err(|e| e.to_string())
}

/// Папка по умолчанию (desktop): <Загрузки>/MangaDL (фолбэк — домашняя папка).
pub fn default_output_dir_data() -> String {
    directories::UserDirs::new()
        .and_then(|u| {
            u.download_dir()
                .map(|d| d.join("MangaDL"))
                .or_else(|| Some(u.home_dir().join("MangaDL")))
        })
        .map(|p| p.display().to_string())
        .unwrap_or_else(|| "MangaDL".into())
}

/// Папка по умолчанию на Android — app-каталог: обычный путь
/// ФС, `FsStorage` пишет туда без SAF. Произвольная папка на Android недоступна.
#[cfg(not(desktop))]
fn app_output_dir(app: &tauri::AppHandle) -> String {
    use tauri::Manager;
    app.path()
        .app_data_dir()
        .map(|p| p.join("MangaDL").display().to_string())
        .unwrap_or_else(|_| "MangaDL".into())
}

#[cfg(desktop)]
#[tauri::command]
pub fn default_output_dir() -> String {
    tracing::debug!(ipc = "default_output_dir", "IPC-команда");
    default_output_dir_data()
}

#[cfg(not(desktop))]
#[tauri::command]
pub fn default_output_dir(app: tauri::AppHandle) -> String {
    tracing::debug!(ipc = "default_output_dir", "IPC-команда");
    app_output_dir(&app)
}

/// Нативный выбор папки назначения — только desktop.
#[cfg(desktop)]
#[tauri::command]
pub async fn pick_output_dir(app: tauri::AppHandle) -> Option<String> {
    tracing::debug!(ipc = "pick_output_dir", "IPC-команда");
    tauri::async_runtime::spawn_blocking(move || {
        app.dialog()
            .file()
            .blocking_pick_folder()
            .and_then(|p| p.into_path().ok())
            .map(|p| p.display().to_string())
    })
    .await
    .ok()
    .flatten()
}

/// На Android выбор произвольной папки недоступен — отдаём app-каталог, чтобы
/// фронт показал реальный путь записи (кнопка «выбрать» = вернуть app-dir).
#[cfg(not(desktop))]
#[tauri::command]
pub async fn pick_output_dir(app: tauri::AppHandle) -> Option<String> {
    tracing::debug!(ipc = "pick_output_dir", "IPC-команда");
    Some(app_output_dir(&app))
}
