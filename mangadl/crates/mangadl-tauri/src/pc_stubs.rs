//! Мобильные заглушки команд ПК (трей, автозапуск, уведомления, обновления):
//! списки команд общие для всех платформ, а плагинов на Android нет.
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
}
#[tauri::command]
pub fn notify_show(_note: Note) {}

#[tauri::command]
pub fn update_status() -> Result<(), String> {
    Err(ONLY_PC.into())
}
#[tauri::command]
pub fn update_check() -> Result<(), String> {
    Err(ONLY_PC.into())
}
#[tauri::command]
pub fn update_install() -> Result<(), String> {
    Err(ONLY_PC.into())
}
