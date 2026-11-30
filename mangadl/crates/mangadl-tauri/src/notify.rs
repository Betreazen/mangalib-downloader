//! Системные уведомления (S4, D26). Все тосты идут отсюда: один путь клика и
//! одна диагностика AUMID. Фронт зовёт `notify_show`; JS-API плагина не
//! открываем (capabilities не расширяются).

use std::path::{Path, PathBuf};
use std::sync::Mutex;

use serde::{Deserialize, Serialize};
use tauri::{AppHandle, Emitter};
use tauri_plugin_notification::NotificationExt;

#[derive(Clone, Debug, Deserialize, Serialize)]
pub struct Note {
    pub title: String,
    pub body: String,
    /// Куда вести по клику: "title:<uid>", "downloads", "about" — решает фронт.
    #[serde(default)]
    pub route: Option<String>,
}

/// Маршрут последнего тоста: Windows сообщает о клике, только пока тост на
/// экране, поэтому «последний» и есть тот, по которому кликнули.
static LAST_ROUTE: Mutex<Option<String>> = Mutex::new(None);

#[derive(Debug, PartialEq, Eq)]
pub enum AumidMode {
    /// exe в `target\debug|release`: тосты от имени PowerShell (dev).
    Dev,
    /// Есть ярлык «Пуск» с AUMID (ставит NSIS): тосты от MangaDL.
    Installed,
    /// AUMID ставится, но ярлыка нет — Windows молча выбросит тост.
    Unregistered,
}

/// Повторяет правило плагина notification 2.8 (desktop.rs): AUMID = identifier,
/// только если exe лежит не в `…\target\debug` и не в `…\target\release`.
pub fn aumid_mode(exe_dir: &Path, shortcuts: &[PathBuf]) -> AumidMode {
    let in_target = ["debug", "release"]
        .iter()
        .any(|t| exe_dir.ends_with(Path::new("target").join(t)));
    if in_target {
        AumidMode::Dev
    } else if shortcuts.iter().any(|p| p.exists()) {
        AumidMode::Installed
    } else {
        AumidMode::Unregistered
    }
}

/// Где NSIS Tauri кладёт ярлык (`$SMPROGRAMS\<папка>\<Product>.lnk` или без папки).
fn start_menu_shortcuts(product: &str) -> Vec<PathBuf> {
    let Some(appdata) = std::env::var_os("APPDATA") else {
        return Vec::new();
    };
    let programs = PathBuf::from(appdata).join(r"Microsoft\Windows\Start Menu\Programs");
    vec![
        programs.join(format!("{product}.lnk")),
        programs.join(product).join(format!("{product}.lnk")),
    ]
}

/// Регистрация клика и предупреждение, если тосты не появятся.
pub fn init(app: &tauri::App) {
    let product = app.package_info().name.clone();
    if let Some(dir) = std::env::current_exe()
        .ok()
        .and_then(|e| e.parent().map(Path::to_path_buf))
    {
        if aumid_mode(&dir, &start_menu_shortcuts(&product)) == AumidMode::Unregistered {
            tracing::warn!(
                exe_dir = %dir.display(),
                "уведомления не появятся: AUMID не зарегистрирован (exe не установлен и не в target\\debug|release)"
            );
        }
    }
    let handle = app.handle().clone();
    let registered = app.notification().on_action(move |_action| {
        crate::tray::show_main(&handle);
        let route = LAST_ROUTE.lock().unwrap_or_else(|e| e.into_inner()).clone();
        let _ = handle.emit("notify://open", serde_json::json!({ "route": route }));
    });
    if let Err(e) = registered {
        tracing::warn!(error = %e, "клик по уведомлению не будет открывать окно");
    }
}

pub fn show(app: &AppHandle, note: &Note) {
    *LAST_ROUTE.lock().unwrap_or_else(|e| e.into_inner()) = note.route.clone();
    if let Err(e) = app
        .notification()
        .builder()
        .title(&note.title)
        .body(&note.body)
        .show()
    {
        tracing::warn!(error = %e, "уведомление не показано");
    }
}

#[tauri::command]
pub fn notify_show(app: AppHandle, note: Note) {
    show(&app, &note);
}

/// Маршрут нажатия до старта фронта — только телефон (`pc_stubs.rs`); на ПК
/// нажатие приходит событием `notify://open` в живое окно.
#[tauri::command]
pub fn notify_take_route() -> Option<String> {
    None
}

// Пути Windows (`E:\x\target\debug`): на Linux `\` не разделитель — CI падал.
// AUMID и ярлыки «Пуск» — только Windows.
#[cfg(all(test, windows))]
mod tests {
    use super::*;

    #[test]
    fn aumid_mode_by_exe_location() {
        let tmp = tempfile::tempdir().unwrap();
        let lnk = tmp.path().join("MangaDL.lnk");
        let none: Vec<PathBuf> = vec![lnk.clone()];
        assert_eq!(
            aumid_mode(Path::new(r"E:\x\mangadl\target\debug"), &none),
            AumidMode::Dev
        );
        assert_eq!(
            aumid_mode(Path::new(r"E:\x\target\release"), &none),
            AumidMode::Dev
        );
        // Свой CARGO_TARGET_DIR / копия стенда: AUMID ставится, ярлыка нет.
        assert_eq!(
            aumid_mode(Path::new(r"E:\x\target\e2e"), &none),
            AumidMode::Unregistered
        );
        std::fs::write(&lnk, b"").unwrap();
        assert_eq!(
            aumid_mode(Path::new(r"C:\Users\u\AppData\Local\MangaDL"), &none),
            AumidMode::Installed
        );
    }
}
