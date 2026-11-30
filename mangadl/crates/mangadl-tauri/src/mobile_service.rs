//! Android: foreground-service на время скачки (спека S5 § 7). Скачка идёт в
//! Rust; сервис держит процесс живым, пока приложение свёрнуто, и показывает
//! прогресс в уведомлении. Очередь — на фронте (по джобу за раз), поэтому
//! сервис живёт ровно один вызов `download_chapters`.
//!
//! Всё, что идёт в UI (событие `download://progress` и уведомление), делает
//! отдельный поток: скачка только кладёт сообщение в канал и никогда не ждёт.
//! На Android `emit` и вызовы плагина проходят через канал wry к главному
//! потоку и могут заблокироваться — раньше скачка из-за этого вставала
//! навсегда (сценарий download-bg). Формы событий не меняются; в очереди
//! остаётся только свежий прогресс — UI нужна последняя цифра, не история.

use std::sync::mpsc;
use std::time::{Duration, Instant};

use tauri::{AppHandle, Emitter};
use tauri_plugin_mangadl_mobile as mobile;

use crate::commands::ProgressEvent;

/// Чаще уведомление обновлять незачем — и система всё равно прореживает.
const NOTIFY_EVERY: Duration = Duration::from_millis(500);

enum Msg {
    Progress(ProgressEvent),
    Stop(String),
}

/// Сервис на время джоба; Drop останавливает его (в т.ч. при ошибке/панике).
pub struct DownloadService {
    tx: mpsc::Sender<Msg>,
    done: usize,
}

impl DownloadService {
    // Разрешение на уведомления (Android 13+) здесь не спрашиваем: это решение
    // пользователя на экране (онбординг / первая скачка, IPC плагина); без
    // разрешения сервис работает, уведомление скрыто.
    pub fn start(app: &AppHandle, title: &str) -> Self {
        let (tx, rx) = mpsc::channel();
        let (app, title) = (app.clone(), title.to_string());
        std::thread::spawn(move || worker(&app, &title, &rx));
        Self { tx, done: 0 }
    }

    /// Из колбэка прогресса скачки: не блокирует.
    pub fn progress(&mut self, event: ProgressEvent) {
        self.done = event.chapters_done;
        let _ = self.tx.send(Msg::Progress(event));
    }
}

impl Drop for DownloadService {
    fn drop(&mut self) {
        let _ = self
            .tx
            .send(Msg::Stop(format!("Скачано глав: {}", self.done)));
    }
}

fn worker(app: &AppHandle, title: &str, rx: &mpsc::Receiver<Msg>) {
    if let Err(e) = mobile::download_service_start(app, title, "Готовлю главы…") {
        tracing::warn!(error = %e, "foreground-service не запустился");
    }
    let mut last_notify: Option<Instant> = None;
    while let Ok(first) = rx.recv() {
        // Схлопываем накопившееся до последнего прогресса; Stop — после него,
        // чтобы итоговая цифра дошла до UI раньше остановки.
        let (mut latest, mut stop) = (None, None);
        for msg in std::iter::once(first).chain(rx.try_iter()) {
            match msg {
                Msg::Progress(ev) => latest = Some(ev),
                Msg::Stop(summary) => {
                    stop = Some(summary);
                    break;
                }
            }
        }
        if let Some(ev) = latest {
            if stop.is_none() && last_notify.is_none_or(|t| t.elapsed() >= NOTIFY_EVERY) {
                last_notify = Some(Instant::now());
                let text = format!(
                    "гл. {} / {} · стр. {} / {}",
                    ev.chapters_done.min(ev.chapters_total),
                    ev.chapters_total,
                    ev.pages_done,
                    ev.pages_total
                );
                let pct = (ev.chapters_done * 100)
                    .checked_div(ev.chapters_total)
                    .map(|v| v.min(100) as u8);
                let _ = mobile::download_service_update(app, &text, pct);
            }
            let _ = app.emit("download://progress", ev);
        }
        if let Some(summary) = stop {
            let _ = mobile::download_service_stop(app, &summary);
            break;
        }
    }
}
