//! IPC-команды основного UI — тонкие обёртки над
//! ядром. Прогресс скачки — событие `download://progress`. Формы JSON
//! проверяют IPC-контракт-тесты. Команды pub в модуле (не в корне крейта —
//! грабля E0255 не срабатывает), регистрация — в `run()`.

use std::sync::atomic::{AtomicBool, Ordering};

use mangadl_core::aggregator::{AggregatedTitle, Aggregator, SourceFailure};
use mangadl_core::library::ImportReport;
use mangadl_core::{
    reader, registry, service, tokens, top, tracker, ChapterInfo, FsStorage, Library, MangaMeta,
    TitleState,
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
/// «Пауза» (D44/Q-S2-7): тот же стоп между главами, но отчёт — paused.
static PAUSE: AtomicBool = AtomicBool::new(false);
/// Rust-инвариант «одна скачка за раз»: фронт сериализует очередь сам, но это
/// дисциплина JS — второй параллельный вызов делил бы общий CANCEL и писал бы
/// в те же папки глав (тот же принцип, что busy-флаг TRACKER).
static DOWNLOAD_BUSY: AtomicBool = AtomicBool::new(false);
/// Отказ скачки, пока библиотека переезжает (library_move держит её целиком).
const MOVING_MSG: &str = "Идёт перенос библиотеки — повторите скачку после него.";

/// Идёт ли ручная скачка — трей спрашивает перед выходом (S4).
#[cfg_attr(not(desktop), allow(dead_code))]
pub(crate) fn download_busy() -> bool {
    DOWNLOAD_BUSY.load(Ordering::SeqCst)
}

pub async fn search_all_data(query: &str, source_ids: Option<Vec<String>>) -> SearchResponse {
    let agg = Aggregator::new(Some(crate::account_hub::tokens()));
    let (mut titles, errors) = agg.search_all(query, source_ids.as_deref(), 5).await;
    for (source_id, _) in &errors {
        crate::account_hub::hub()
            .reports
            .add(Some(source_id), "search", "error");
    }
    // Как в CLI: группы с наибольшим числом сайтов — сверху.
    titles.sort_by_key(|t| std::cmp::Reverse(t.matches.len()));
    SearchResponse {
        titles,
        errors: errors.into_iter().map(Into::into).collect(),
    }
}

pub async fn enrich_title_data(mut title: AggregatedTitle) -> EnrichResponse {
    let agg = Aggregator::new(Some(crate::account_hub::tokens()));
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
    let token = crate::account_hub::tokens().get(source_id).cloned();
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
    // Необязательный (D14): старый фронт его не шлёт → None.
    adult: Option<bool>,
) -> Result<service::DownloadReport, String> {
    tracing::debug!(
        ipc = "download_chapters",
        source_id,
        manga_title,
        chapters = chapters.len(),
        "IPC-команда"
    );
    let token = crate::account_hub::tokens().get(&source_id).cloned();
    let src = registry::create_source(&source_id, token)
        .ok_or_else(|| format!("Неизвестный источник: {source_id}"))?;
    if crate::library_move::moving() {
        return Err(MOVING_MSG.into());
    }
    if DOWNLOAD_BUSY.swap(true, Ordering::SeqCst) {
        return Err("Скачка уже идёт — дождитесь её или отмените.".into());
    }
    // Drop-guard: флаг снимается при любом выходе (в т.ч. панике сервиса).
    struct Busy;
    impl Drop for Busy {
        fn drop(&mut self) {
            DOWNLOAD_BUSY.store(false, Ordering::SeqCst);
        }
    }
    let _busy = Busy;
    CANCEL.store(false, Ordering::Relaxed);
    PAUSE.store(false, Ordering::Relaxed);

    let storage = FsStorage::new(&output_root);
    let library = Library::new(&output_root);
    // Android (S5 § 7): foreground-service на время джоба — не убьётся свёрнутым.
    #[cfg(target_os = "android")]
    let fgs = std::sync::Mutex::new(crate::mobile_service::DownloadService::start(
        &app,
        &manga_title,
    ));
    let progress = |msg: &str, ch: usize, ch_total: usize, p: usize, p_total: usize| {
        let event = ProgressEvent {
            message: msg.to_string(),
            chapters_done: ch,
            chapters_total: ch_total,
            pages_done: p,
            pages_total: p_total,
        };
        // Android: emit — из потока сервиса, не из потока скачки (на Android
        // emit может заблокироваться в канале wry, и скачка вставала).
        #[cfg(target_os = "android")]
        if let Ok(mut s) = fgs.lock() {
            s.progress(event);
            return;
        }
        // Потерянное событие не должно ронять скачку.
        let _ = app.emit("download://progress", event);
    };
    let cancelled = || CANCEL.load(Ordering::Relaxed) || PAUSE.load(Ordering::Relaxed);
    let manga = service::MangaRef {
        title: &manga_title,
        manga_id: &manga_id,
        cover_url: cover.as_deref().unwrap_or(""),
        adult,
    };
    let mut report = service::download_chapters(
        src.as_ref(),
        &manga,
        &chapters,
        &storage,
        &library,
        &opts,
        Some(&progress),
        Some(&cancelled),
    )
    .await;
    if report.busy && crate::library_move::moving() {
        return Err(MOVING_MSG.into());
    }
    if report.busy {
        // Тайтл докачивает трекер: «Отмена» его не останавливает.
        return Err("Этот тайтл сейчас докачивает трекер — повторите позже.".into());
    }
    // Отмена важнее паузы: нажали обе — задание отменено целиком.
    if report.cancelled && PAUSE.load(Ordering::Relaxed) && !CANCEL.load(Ordering::Relaxed) {
        report.mark_paused();
    }
    note_download(&library, &manga_title, &source_id, &report);
    if report.chapters_done > 0 {
        // Инвентарь тайтла (S4 §3.2): новые главы видны другим устройствам.
        crate::devices::publish_soon(&output_root, Some(manga_title.clone()));
    }
    Ok(report)
}

/// v3: тайтл — в аккаунт (по нему сервер склеивает дубли, спека §4), сбои
/// глав — в отчёты (D38: только счётчики, без текстов).
fn note_download(
    library: &Library,
    title: &str,
    source_id: &str,
    report: &service::DownloadReport,
) {
    let hub = crate::account_hub::hub();
    if report.chapters_failed > 0 {
        hub.reports
            .add(Some(source_id), "download", "chapter_failed");
    }
    let (Some(a), Some(mut meta)) = (hub.active(), library.read_meta(title)) else {
        return;
    };
    // D60: тайтл уже есть в аккаунте (скачан на другом ПК) — сразу его uid,
    // чтобы прогресс не отвязался и тайтл не задвоился до склейки на сервере.
    if let Ok(Some(uid)) = a.account.uid_for_sources(&meta.sources) {
        if uid != meta.uid && library.set_uid(title, &uid).is_ok() {
            meta.uid = uid;
        }
    }
    if let Err(e) = a.account.put_title(&meta) {
        tracing::warn!(error = %e, "тайтл не записан в аккаунт");
    }
    hub.kick();
}

#[tauri::command]
pub fn cancel_download() {
    tracing::debug!(ipc = "cancel_download", "IPC-команда");
    CANCEL.store(true, Ordering::Relaxed);
}

/// «Пауза»: дочитать идущую главу и остановиться; остаток — `chapters_remaining`.
#[tauri::command]
pub fn pause_download() {
    tracing::debug!(ipc = "pause_download", "IPC-команда");
    PAUSE.store(true, Ordering::Relaxed);
}

/// Источники, для которых сохранён токен (сами токены фронту не отдаём).
#[tauri::command]
pub fn list_tokens() -> Vec<String> {
    tracing::debug!(ipc = "list_tokens", "IPC-команда");
    // v3: личные логины аккаунта (мастер сюда не входит); без входа — tokens.json.
    crate::account_hub::token_ids()
}

#[tauri::command]
pub fn save_token(app: tauri::AppHandle, source_id: String, token: String) -> Result<(), String> {
    // Значение токена НЕ логируем — только source_id (security-правило).
    tracing::debug!(ipc = "save_token", source_id, "IPC-команда");
    crate::account_hub::save_token(&source_id, &token)?;
    // Сразу проверить новый вход: экран получит login://state.
    crate::logins::check_soon(&app, &source_id);
    Ok(())
}

/// Строка переноса логинов на другое устройство. Значение НЕ логируем.
/// Не `cfg(desktop)`: перенос нужен именно на телефоне, а файловый экспорт
/// (`state_export`) там недоступен — диалог отдаёт SAF-URI без пути ФС.
#[tauri::command]
pub fn tokens_export_blob() -> String {
    tracing::debug!(ipc = "tokens_export_blob", "IPC-команда");
    tokens::export_blob()
}

/// Принять строку переноса и сохранить логины. Возвращает число перенесённых.
#[tauri::command]
pub fn tokens_import_blob(blob: String) -> Result<usize, String> {
    tracing::debug!(ipc = "tokens_import_blob", "IPC-команда");
    let n = tokens::import_blob(&blob)?;
    tracing::info!(count = n, "логины перенесены строкой");
    Ok(n)
}

#[tauri::command]
pub fn clear_token(app: tauri::AppHandle, source_id: String) -> Result<(), String> {
    tracing::debug!(ipc = "clear_token", source_id, "IPC-команда");
    crate::account_hub::clear_token(&source_id)?;
    crate::logins::check_soon(&app, &source_id);
    Ok(())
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
    // spawn_blocking: скан большой библиотеки — секунды блокирующего I/O.
    let list = tauri::async_runtime::spawn_blocking(move || reader::scan(&lib))
        .await
        .unwrap_or_else(|e| {
            tracing::warn!(error = %e, "library_list: скан упал");
            Vec::new()
        });
    // Инвентарь устройства (S4 §3.2): полный скан уже был, сверка — в фоне.
    crate::devices::publish_soon(&output_root, None);
    list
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
    tauri::async_runtime::spawn_blocking(move || -> Result<LibraryTitleDetail, String> {
        // Состояние — тот же источник, что у state_get: после входа — БД
        // аккаунта, а не state.json v2 (иначе экраны показывают устаревшее).
        let state = title_state(&lib, &dir)?;
        Ok(LibraryTitleDetail {
            meta: lib.read_meta(&dir),
            state,
            chapters: reader::chapter_list(&lib.title_dir(&dir)),
        })
    })
    .await
    .map_err(|e| e.to_string())?
}

/// «Удалить с этого ПК» (D65 п.3): папка тайтла целиком, строго внутри
/// `Library/` и не во время его скачки (service::delete_title). Состояние
/// аккаунта (прогресс, закладки) не трогаем — тайтл останется в «Не на этом
/// ПК»; инвентарь пересчитывается полным сканом, пропавший тайтл — tombstone.
#[tauri::command]
pub async fn library_delete_title(output_root: String, dir: String) -> Result<(), String> {
    tracing::debug!(ipc = "library_delete_title", dir, "IPC-команда");
    let lib = Library::new(&output_root);
    tauri::async_runtime::spawn_blocking(move || service::delete_title(&lib, &dir))
        .await
        .map_err(|e| e.to_string())?
        .map_err(|e| e.to_string())?;
    crate::devices::publish_soon(&output_root, None);
    Ok(())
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
    tauri::async_runtime::spawn_blocking(move || {
        let pages = reader::chapter_pages(&lib.title_dir(&dir), &chapter_dir);
        let webtoon = reader::detect_webtoon(&pages);
        ReaderPages {
            pages: pages.iter().map(|p| p.display().to_string()).collect(),
            webtoon,
        }
    })
    .await
    .map_err(|e| e.to_string())
}

/// Аккаунт и uid тайтла для state-команд. `None` — без входа (v2: state.json)
/// или папка без manga.json (показывать нечего, как в v2).
fn account_title(
    lib: &Library,
    dir: &str,
) -> Option<(std::sync::Arc<crate::account_hub::Active>, String)> {
    let active = crate::account_hub::hub().active()?;
    let mut meta = lib.read_meta(dir)?;
    if meta.uid.is_empty() {
        // Тайтл v2 без uid: выдать (миграция v3) и перечитать.
        lib.set_uid(dir, &uuid::Uuid::now_v7().to_string()).ok()?;
        meta = lib.read_meta(dir)?;
    }
    Some((active, meta.uid))
}

/// v3: состояние тайтла — проекция записей аккаунта; без входа — state.json v2.
#[tauri::command]
pub fn state_get(output_root: String, dir: String) -> Result<TitleState, String> {
    tracing::debug!(ipc = "state_get", dir, "IPC-команда");
    safe_component(&dir)?;
    title_state(&Library::new(&output_root), &dir)
}

/// Состояние тайтла: проекция записей аккаунта, без входа — state.json v2.
/// Общее для state_get и library_title.
fn title_state(lib: &Library, dir: &str) -> Result<TitleState, String> {
    match account_title(lib, dir) {
        Some((a, uid)) => a.account.title_state(&uid).map_err(|e| e.to_string()),
        None => Ok(lib.read_state(dir)),
    }
}

/// Патч состояния. v3: каждое поле — локальная правка аккаунта (время ставит
/// аккаунт, не фронт) + синк через 2 с; без входа — merge с state.json v2.
#[tauri::command]
pub fn state_patch(
    output_root: String,
    dir: String,
    patch: TitleState,
) -> Result<TitleState, String> {
    tracing::debug!(ipc = "state_patch", dir, "IPC-команда");
    safe_component(&dir)?;
    let lib = Library::new(&output_root);
    let Some((a, uid)) = account_title(&lib, &dir) else {
        return lib.write_state(&dir, &patch).map_err(|e| e.to_string());
    };
    let st = a
        .account
        .patch_state(&uid, &patch)
        .map_err(|e| e.to_string())?;
    crate::account_hub::hub().kick();
    Ok(st)
}

/// Удаление закладки. v3 — tombstone (не вернётся с другого устройства).
#[tauri::command]
pub fn remove_bookmark(
    output_root: String,
    dir: String,
    key: String,
) -> Result<TitleState, String> {
    tracing::debug!(ipc = "remove_bookmark", dir, key, "IPC-команда");
    safe_component(&dir)?;
    let lib = Library::new(&output_root);
    let Some((a, uid)) = account_title(&lib, &dir) else {
        return lib.remove_bookmark(&dir, &key).map_err(|e| e.to_string());
    };
    let st = a
        .account
        .remove_bookmark(&uid, &key)
        .map_err(|e| e.to_string())?;
    crate::account_hub::hub().kick();
    Ok(st)
}

// ---------- Кабинет / трекер / экспорт (Ф3) ----------

/// Статус трекера для кабинета: идёт ли проверка, когда была последняя,
/// её отчёты (бейджи «+N» строит фронт).
#[derive(Clone, Default, Serialize)]
pub struct TrackerStatus {
    pub running: bool,
    pub last_run: Option<u64>,
    pub reports: Vec<tracker::TrackReport>,
}

/// Последний результат трекера (одна проверка на приложение за раз).
static TRACKER: std::sync::Mutex<TrackerStatus> = std::sync::Mutex::new(TrackerStatus {
    running: false,
    last_run: None,
    reports: Vec::new(),
});

fn unix_now() -> u64 {
    std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .unwrap_or_default()
        .as_secs()
}

/// Проверка новых глав всех tracked-тайтлов + автодокачка. Планировщик —
/// на фронте (интервал живёт в настройках UI): старт приложения + таймер +
/// кнопка «проверить сейчас» зовут одну и ту же команду.
#[tauri::command]
pub async fn tracker_check_now(
    app: tauri::AppHandle,
    output_root: String,
) -> Result<Vec<tracker::TrackReport>, String> {
    tracing::debug!(ipc = "tracker_check_now", "IPC-команда");
    {
        let mut st = TRACKER.lock().unwrap_or_else(|e| e.into_inner());
        if st.running {
            return Err("Проверка уже идёт.".into());
        }
        st.running = true;
    }
    // Drop-guard: running снимается при любом выходе, в т.ч. панике check_all.
    struct Running;
    impl Drop for Running {
        fn drop(&mut self) {
            TRACKER.lock().unwrap_or_else(|e| e.into_inner()).running = false;
        }
    }
    let running = Running;
    let lib = Library::new(&output_root);
    let storage = FsStorage::new(&output_root);
    let toks = crate::account_hub::tokens();
    let make = move |id: &str| registry::create_source(id, toks.get(id).cloned());
    let reports = tracker::check_all(&make, &lib, &storage, &tracker::TrackOpts::default()).await;
    {
        let mut st = TRACKER.lock().unwrap_or_else(|e| e.into_inner());
        st.last_run = Some(unix_now());
        st.reports = reports.clone();
    }
    // Флаг снимает только guard (иначе его Drop мог бы сбросить флаг уже
    // следующей проверки) — и до события, чтобы Кабинет не увидел «идёт».
    drop(running);
    // Кабинет обновляет бейджи по событию (проверка могла идти из таймера).
    let _ = app.emit("tracker://done", &reports);
    Ok(reports)
}

#[tauri::command]
pub fn tracker_status() -> TrackerStatus {
    tracing::debug!(ipc = "tracker_status", "IPC-команда");
    TRACKER.lock().expect("лок трекера не отравлен").clone()
}

/// Экспорт состояния библиотеки в json-файл через диалог сохранения.
/// None — пользователь отменил диалог.
#[cfg(desktop)]
#[tauri::command]
pub async fn state_export(
    app: tauri::AppHandle,
    output_root: String,
) -> Result<Option<String>, String> {
    tracing::debug!(ipc = "state_export", "IPC-команда");
    let file = Library::new(&output_root).export();
    let picked = tauri::async_runtime::spawn_blocking(move || {
        app.dialog()
            .file()
            .set_file_name("mangadl-state.json")
            .add_filter("JSON", &["json"])
            .blocking_save_file()
            .and_then(|p| p.into_path().ok())
    })
    .await
    .map_err(|e| e.to_string())?;
    let Some(path) = picked else {
        return Ok(None);
    };
    let bytes = serde_json::to_vec_pretty(&file).map_err(|e| e.to_string())?;
    std::fs::write(&path, bytes).map_err(|e| e.to_string())?;
    Ok(Some(path.display().to_string()))
}

/// Импорт состояния из json-файла: merge/создание заглушек (library::import).
/// None — пользователь отменил диалог.
#[cfg(desktop)]
#[tauri::command]
pub async fn state_import(
    app: tauri::AppHandle,
    output_root: String,
) -> Result<Option<ImportReport>, String> {
    tracing::debug!(ipc = "state_import", "IPC-команда");
    let picked = tauri::async_runtime::spawn_blocking(move || {
        app.dialog()
            .file()
            .add_filter("JSON", &["json"])
            .blocking_pick_file()
            .and_then(|p| p.into_path().ok())
    })
    .await
    .map_err(|e| e.to_string())?;
    let Some(path) = picked else {
        return Ok(None);
    };
    let bytes = std::fs::read(&path).map_err(|e| e.to_string())?;
    let file: mangadl_core::library::ExportFile =
        serde_json::from_slice(&bytes).map_err(|e| format!("не файл экспорта MangaDL: {e}"))?;
    Ok(Some(Library::new(&output_root).import(&file)))
}

/// На Android диалог возвращает SAF-URI без пути ФС — экспорт/импорт пока
/// только на ПК (ТЗ №1: отлаживаем сначала Windows; SAF — follow-up).
#[cfg(not(desktop))]
#[tauri::command]
pub async fn state_export(_output_root: String) -> Result<Option<String>, String> {
    Err("Экспорт пока доступен только на ПК.".into())
}

#[cfg(not(desktop))]
#[tauri::command]
pub async fn state_import(_output_root: String) -> Result<Option<ImportReport>, String> {
    Err("Импорт пока доступен только на ПК.".into())
}

/// План докачки недостающих глав тайтла (Ф5): задания «(сайт, главы)» по
/// chapter_sources; фронт кладёт их в очередь обычными download_chapters.
#[derive(Serialize)]
pub struct RestorePlan {
    pub jobs: Vec<tracker::RestoreJob>,
    pub errors: Vec<String>,
}

#[tauri::command]
pub async fn plan_restore(output_root: String, dir: String) -> Result<RestorePlan, String> {
    tracing::debug!(ipc = "plan_restore", dir, "IPC-команда");
    safe_component(&dir)?;
    let lib = Library::new(&output_root);
    let toks = crate::account_hub::tokens();
    let make = move |id: &str| registry::create_source(id, toks.get(id).cloned());
    let (jobs, errors) = tracker::plan_restore(&make, &lib, &dir).await;
    Ok(RestorePlan { jobs, errors })
}

// ---------- Топ-100 (Ф4) ----------

/// Кэш топа `<app-dir>/topcache.json` (ТЗ №13): показ мгновенно, обновление
/// при возрасте >24ч или по кнопке — политику держит фронт.
#[derive(Clone, Serialize, serde::Deserialize)]
pub struct TopCache {
    pub version: u32,
    pub updated_at: u64,
    pub entries: Vec<top::TopEntry>,
    /// Сбои сайтов последнего сбора (топ построен по остальным).
    pub errors: Vec<String>,
}

/// Источники топа v1 (ТЗ №11); mangadex отложен — гео-блок каталога.
const TOP_SOURCES: [&str; 3] = ["mangalib", "remanga", "senkuro"];

fn top_cache_path(app: &tauri::AppHandle) -> Option<std::path::PathBuf> {
    // MANGADL_HOME (E2E-стенд) уводит данные приложения из профиля пользователя.
    tokens::home_override()
        .map(|h| h.join("app-data"))
        .or_else(|| app.path().app_data_dir().ok())
        .map(|d| d.join("topcache.json"))
}

#[tauri::command]
pub fn top_get(app: tauri::AppHandle) -> Option<TopCache> {
    tracing::debug!(ipc = "top_get", "IPC-команда");
    let bytes = std::fs::read(top_cache_path(&app)?).ok()?;
    serde_json::from_slice(&bytes).ok()
}

#[tauri::command]
pub async fn top_refresh(app: tauri::AppHandle) -> Result<TopCache, String> {
    tracing::debug!(ipc = "top_refresh", "IPC-команда");
    let toks = crate::account_hub::tokens();
    let sources: Vec<Box<dyn mangadl_core::MangaSource>> = TOP_SOURCES
        .iter()
        .filter_map(|id| registry::create_source(id, toks.get(*id).cloned()))
        .collect();
    let (entries, errors) = top::collect(&sources, top::PER_SITE_LIMIT).await;
    if entries.is_empty() {
        // Все сайты легли — кэш не затираем пустым топом. Ошибок может не быть
        // (сайты ответили пустым каталогом или ни одного не создалось) — тогда
        // говорим это, а не «Топ не собрался:» с пустым хвостом.
        let why = if errors.is_empty() {
            "сайты не вернули ни одного тайтла".to_string()
        } else {
            errors.join("; ")
        };
        return Err(format!("Топ не собрался: {why}"));
    }
    let cache = TopCache {
        version: 1,
        updated_at: unix_now(),
        entries: top::build_top(&entries, top::DEFAULT_M, 100),
        errors,
    };
    if let Some(path) = top_cache_path(&app) {
        if let Some(dir) = path.parent() {
            let _ = std::fs::create_dir_all(dir);
        }
        // Сбой записи кэша не фатален — топ уже собран и уйдёт фронту.
        if let Ok(bytes) = serde_json::to_vec_pretty(&cache) {
            if let Err(e) = std::fs::write(&path, bytes) {
                tracing::warn!(error = %e, "кэш топа не записался");
            }
        }
    }
    Ok(cache)
}

/// Свободное место (байты) на диске, где лежит `path`: «Свободно N ГБ» у папки
/// в онбординге (S2). Папки может ещё не быть — берётся ближайший предок.
#[tauri::command]
pub fn disk_free(path: String) -> Result<u64, String> {
    let p = std::path::Path::new(&path);
    let existing = p
        .ancestors()
        .find(|a| a.exists())
        .ok_or_else(|| format!("Нет такого диска: {path}"))?;
    free_space(existing).map_err(|e| e.to_string())
}

#[cfg(windows)]
fn free_space(p: &std::path::Path) -> std::io::Result<u64> {
    use std::os::windows::ffi::OsStrExt;
    let wide: Vec<u16> = p.as_os_str().encode_wide().chain(Some(0)).collect();
    let mut free = 0u64;
    // SAFETY: `wide` — нуль-терминированная UTF-16 строка, живёт до конца вызова;
    // `free` — валидный *mut u64; остальные выходы необязательны (null).
    let ok = unsafe {
        windows_sys::Win32::Storage::FileSystem::GetDiskFreeSpaceExW(
            wide.as_ptr(),
            &mut free,
            std::ptr::null_mut(),
            std::ptr::null_mut(),
        )
    };
    if ok == 0 {
        Err(std::io::Error::last_os_error())
    } else {
        Ok(free)
    }
}

#[cfg(unix)]
fn free_space(p: &std::path::Path) -> std::io::Result<u64> {
    let s = rustix::fs::statvfs(p)?;
    Ok(s.f_bavail * s.f_frsize)
}

/// Папка по умолчанию (desktop): <Загрузки>/MangaDL (фолбэк — домашняя папка).
pub fn default_output_dir_data() -> String {
    if let Some(home) = tokens::home_override() {
        return home.join("MangaDL").display().to_string();
    }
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

/// Android (S5 § 8): с «Доступом ко всем файлам» — общая папка MangaDL
/// (переживает удаление приложения, видна файловым менеджерам). Без него —
/// открываем системный экран разрешения и пока отдаём app-каталог; после
/// разрешения повторное «выбрать» вернёт общую папку.
#[cfg(not(desktop))]
#[tauri::command]
pub async fn pick_output_dir(app: tauri::AppHandle) -> Option<String> {
    tracing::debug!(ipc = "pick_output_dir", "IPC-команда");
    use tauri_plugin_mangadl_mobile as mobile;
    match mobile::storage_status(&app) {
        Ok(st) if st.all_files => Some(st.shared_dir),
        _ => {
            let _ = mobile::storage_request_all_files(&app);
            Some(app_output_dir(&app))
        }
    }
}
