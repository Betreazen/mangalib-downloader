//! Мобильные заглушки команд ПК (трей, автозапуск) и уведомления телефона:
//! списки команд общие для всех платформ, а плагинов трея на Android нет.
//! Обновления APK — `mobile_updater.rs`.
const ONLY_PC: &str = "Доступно только на ПК.";

#[tauri::command]
pub fn tray_get() -> bool {
    false
}
#[tauri::command]
pub fn tray_set(_enabled: bool) -> Result<(), String> {
    Err(ONLY_PC.into())
}
#[tauri::command]
pub fn tray_status(_text: String) {}
#[tauri::command]
pub fn autostart_get() -> Result<bool, String> {
    Ok(false)
}
#[tauri::command]
pub fn autostart_set(_enabled: bool) -> Result<(), String> {
    Err(ONLY_PC.into())
}
#[cfg(feature = "devtools")]
pub mod debug {
    #[tauri::command]
    pub fn tray_debug_state() -> Result<(), String> {
        Err(super::ONLY_PC.into())
    }
    #[tauri::command]
    pub fn tray_debug_click(_id: String) {}
    #[tauri::command]
    pub fn tray_debug_close() -> Result<(), String> {
        Err(super::ONLY_PC.into())
    }
}

#[derive(serde::Deserialize)]
pub struct Note {
    pub title: String,
    pub body: String,
    /// Экран по клику (ПК, `notify://open`). ponytail: на телефоне клик пока
    /// просто открывает приложение; маршрут — когда понадобится.
    #[serde(default)]
    #[allow(dead_code)]
    pub route: Option<String>,
}

/// Уведомление-событие через мобильный плагин (спека S5 § 7). Отдельный поток:
/// вызов Kotlin блокирует до ответа, а sync-команды Tauri идут на главном потоке.
pub fn show(app: &tauri::AppHandle, note: &Note) {
    let (app, title, body) = (app.clone(), note.title.clone(), note.body.clone());
    std::thread::spawn(move || {
        if let Err(e) = tauri_plugin_mangadl_mobile::notify(&app, &title, &body) {
            tracing::warn!(error = %e, "уведомление не показано");
        }
    });
}

#[tauri::command]
pub fn notify_show(app: tauri::AppHandle, note: Note) {
    show(&app, &note);
}
