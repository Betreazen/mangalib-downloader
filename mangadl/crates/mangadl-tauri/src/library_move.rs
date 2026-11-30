//! Перенос библиотеки при смене папки вывода (Настройки → «Скачивание»).
//! Логика — `mangadl_core::library_move`; здесь план с местом на диске,
//! захват библиотеки на время переноса и событие прогресса `library://move`.

use std::path::Path;
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::{Duration, Instant};

use mangadl_core::library_move::{self, MoveReport};
use mangadl_core::service;
use serde::Serialize;
use tauri::Emitter;

/// Идёт перенос: ручная скачка и автодокачка не стартуют.
static MOVING: AtomicBool = AtomicBool::new(false);
/// Не чаще раза в столько шлём прогресс (тысячи мелких файлов).
const EMIT_EVERY: Duration = Duration::from_millis(150);
const GB: f64 = 1024.0 * 1024.0 * 1024.0;

pub(crate) fn moving() -> bool {
    MOVING.load(Ordering::SeqCst)
}

/// План для диалога подтверждения.
#[derive(Debug, Serialize)]
pub struct MovePlanIpc {
    pub titles: usize,
    pub files: u64,
    pub bytes: u64,
    /// Нужно копирование (другой диск или слияние) — тогда важно место.
    pub needs_copy: bool,
    /// Свободно на диске новой папки; `None` — не узнали.
    pub free_bytes: Option<u64>,
}

impl MovePlanIpc {
    fn short_of_space(&self) -> Option<String> {
        let free = self.free_bytes?;
        (self.needs_copy && free < self.bytes).then(|| {
            format!(
                "Не хватает места: нужно {:.1} ГБ, свободно {:.1} ГБ.",
                self.bytes as f64 / GB,
                free as f64 / GB
            )
        })
    }
}

#[tauri::command]
pub async fn library_move_plan(from: String, to: String) -> Result<MovePlanIpc, String> {
    tracing::debug!(ipc = "library_move_plan", "IPC-команда");
    tauri::async_runtime::spawn_blocking(move || plan_data(&from, &to))
        .await
        .map_err(|e| e.to_string())?
}

pub fn plan_data(from: &str, to: &str) -> Result<MovePlanIpc, String> {
    let p = library_move::plan(Path::new(from), Path::new(to)).map_err(|e| e.to_string())?;
    Ok(MovePlanIpc {
        titles: p.titles,
        files: p.files,
        bytes: p.bytes,
        needs_copy: p.needs_copy,
        free_bytes: crate::commands::disk_free(to.to_string()).ok(),
    })
}

/// Перенос `from/Library` → `to/Library` в фоне. Путь вывода в настройках
/// меняет фронт — только после `Ok` (ошибка → старое место остаётся рабочим).
#[tauri::command]
pub async fn library_move(
    app: tauri::AppHandle,
    from: String,
    to: String,
) -> Result<MoveReport, String> {
    tracing::debug!(ipc = "library_move", "IPC-команда");
    let lock = service::lock_library()
        .ok_or("Идёт скачка — поставьте очередь на паузу и дождитесь остановки.")?;
    if MOVING.swap(true, Ordering::SeqCst) {
        return Err("Перенос уже идёт.".into());
    }
    struct Moving;
    impl Drop for Moving {
        fn drop(&mut self) {
            MOVING.store(false, Ordering::SeqCst);
        }
    }
    let moving = Moving;
    tauri::async_runtime::spawn_blocking(move || {
        let (_lock, _moving) = (lock, moving);
        let plan = plan_data(&from, &to)?;
        if let Some(msg) = plan.short_of_space() {
            return Err(msg);
        }
        let mut last: Option<Instant> = None;
        let mut emit = |p: &library_move::MoveProgress| {
            let fin = p.done_files == p.total_files;
            if fin || last.is_none_or(|t| t.elapsed() >= EMIT_EVERY) {
                last = Some(Instant::now());
                // Потерянное событие не должно ронять перенос.
                let _ = app.emit("library://move", p);
            }
        };
        let report = library_move::move_library(Path::new(&from), Path::new(&to), true, &mut emit)
            .map_err(|e| e.to_string())?;
        // Новый корень — сразу и для автодокачки (до того, как фронт пришлёт
        // set_output_root): иначе она могла бы заново создать старую Library/.
        *crate::account_hub::hub()
            .output_root
            .lock()
            .unwrap_or_else(|p| p.into_inner()) = Some(to.clone());
        tracing::info!(
            renamed = report.renamed,
            titles = report.titles,
            bytes = report.bytes,
            conflicts = report.conflicts.len(),
            "библиотека перенесена"
        );
        Ok(report)
    })
    .await
    .map_err(|e| e.to_string())?
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn space_warning_only_when_copy_needs_more_than_free() {
        let p = |needs_copy, bytes, free| MovePlanIpc {
            titles: 1,
            files: 1,
            bytes,
            needs_copy,
            free_bytes: free,
        };
        assert!(p(true, 10, Some(5)).short_of_space().is_some());
        assert!(p(true, 5, Some(10)).short_of_space().is_none());
        assert!(p(false, 10, Some(5)).short_of_space().is_none(), "rename");
        assert!(p(true, 10, None).short_of_space().is_none());
    }
}
