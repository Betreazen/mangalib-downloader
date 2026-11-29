//! Хранение сессии сервера — ЕДИНСТВЕННАЯ точка доступа (спека S1 §7.6, §16).
//! - MANGADL_HOME (стенд E2E, D47) → файл `<accounts>/<user>/session`: стенд
//!   не пишет в настоящий Credential Manager / Keystore;
//! - Windows → Credential Manager (сервис `MangaDL`, имя `<server>/<user>`);
//! - Android → Keystore через плагин S5 (`tauri_plugin_mangadl_mobile`), ключ `<server>/<user>`;
//! - прочие desktop → файл, как под MANGADL_HOME.
use std::path::PathBuf;

#[cfg(windows)]
const SERVICE: &str = "MangaDL";

fn file(user: &str) -> Option<PathBuf> {
    Some(
        crate::account_hub::hub()
            .accounts_dir()?
            .join(user)
            .join("session"),
    )
}

fn use_file() -> bool {
    mangadl_core::tokens::home_override().is_some() || !cfg!(any(windows, target_os = "android"))
}

fn key(server: &str, user: &str) -> String {
    format!("{server}/{user}")
}

#[cfg(windows)]
fn entry(server: &str, user: &str) -> Result<keyring::Entry, String> {
    keyring::Entry::new(SERVICE, &key(server, user)).map_err(|e| e.to_string())
}

/// Хэндл приложения для плагина Keystore. Только Android: на ПК AppHandle в
/// статике/хабе затянул бы оконный API в тестовый exe (0xc0000139, CLAUDE.md).
#[cfg(target_os = "android")]
static APP: std::sync::OnceLock<tauri::AppHandle> = std::sync::OnceLock::new();

#[cfg(target_os = "android")]
pub fn set_app(app: tauri::AppHandle) {
    let _ = APP.set(app);
}

#[cfg(target_os = "android")]
fn app() -> Result<&'static tauri::AppHandle, String> {
    APP.get()
        .ok_or_else(|| "приложение ещё не запущено".to_string())
}

pub fn save(server: &str, user: &str, session: &str) -> Result<(), String> {
    if use_file() {
        let path = file(user).ok_or("нет папки данных приложения")?;
        if let Some(dir) = path.parent() {
            std::fs::create_dir_all(dir).map_err(|e| e.to_string())?;
        }
        return std::fs::write(path, session).map_err(|e| e.to_string());
    }
    #[cfg(windows)]
    return entry(server, user)?
        .set_password(session)
        .map_err(|e| format!("Credential Manager: {e}"));
    #[cfg(target_os = "android")]
    return tauri_plugin_mangadl_mobile::session_save(app()?, &key(server, user), session);
    #[cfg(not(any(windows, target_os = "android")))]
    {
        let _ = key(server, user);
        unreachable!("на этой платформе сессия всегда в файле (use_file)")
    }
}

pub fn load(server: &str, user: &str) -> Option<String> {
    if use_file() {
        return std::fs::read_to_string(file(user)?).ok();
    }
    #[cfg(windows)]
    return entry(server, user).ok()?.get_password().ok();
    #[cfg(target_os = "android")]
    return tauri_plugin_mangadl_mobile::session_load(app().ok()?, &key(server, user))
        .ok()
        .flatten();
    #[cfg(not(any(windows, target_os = "android")))]
    {
        let _ = key(server, user);
        None
    }
}

pub fn clear(server: &str, user: &str) {
    if use_file() {
        if let Some(p) = file(user) {
            let _ = std::fs::remove_file(p);
        }
        return;
    }
    #[cfg(windows)]
    if let Ok(e) = entry(server, user) {
        let _ = e.delete_credential();
    }
    #[cfg(target_os = "android")]
    if let Ok(app) = app() {
        let _ = tauri_plugin_mangadl_mobile::session_clear(app, &key(server, user));
    }
    let _ = key(server, user);
}
