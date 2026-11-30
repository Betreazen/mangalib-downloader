//! Android: foreground-service на время скачки (спека S5 § 7). Скачка идёт в
//! Rust; сервис держит процесс живым, пока приложение свёрнуто, и показывает
//! прогресс в уведомлении. Очередь — на фронте (по джобу за раз), поэтому
//! сервис живёт ровно один вызов `download_chapters`. Формы событий
//! `download://progress` не меняются.

use std::sync::atomic::{AtomicBool, Ordering};

use tauri::AppHandle;
use tauri_plugin_mangadl_mobile as mobile;

static ASKED: AtomicBool = AtomicBool::new(false);

/// Сервис на время джоба; Drop останавливает его (в т.ч. при ошибке/панике).
pub struct DownloadService {
    app: AppHandle,
    done: usize,
}

impl DownloadService {
    pub fn start(app: &AppHandle, title: &str) -> Self {
        // Разрешение на уведомления (Android 13+) — один раз, не задерживая
        // скачку: диалог ждёт пользователя, сервис работает и без него.
        if !ASKED.swap(true, Ordering::Relaxed) {
            let a = app.clone();
            tauri::async_runtime::spawn_blocking(move || {
                let _ = mobile::request_notification_permission(&a);
            });
        }
        if let Err(e) = mobile::download_service_start(app, title, "Готовлю главы…") {
            tracing::warn!(error = %e, "foreground-service не запустился");
        }
        Self {
            app: app.clone(),
            done: 0,
        }
    }

    /// Из колбэка прогресса: «гл. 3 / 40 · стр. 7 / 18».
    pub fn progress(&mut self, ch: usize, ch_total: usize, p: usize, p_total: usize) {
        self.done = ch;
        let text = format!(
            "гл. {} / {ch_total} · стр. {p} / {p_total}",
            ch.min(ch_total)
        );
        let pct = (ch * 100).checked_div(ch_total).map(|v| v.min(100) as u8);
        let _ = mobile::download_service_update(&self.app, &text, pct);
    }
}

impl Drop for DownloadService {
    fn drop(&mut self) {
        let summary = format!("Скачано глав: {}", self.done);
        let _ = mobile::download_service_stop(&self.app, &summary);
    }
}
