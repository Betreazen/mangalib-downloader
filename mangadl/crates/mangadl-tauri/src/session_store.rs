//! Хранение сессии сервера — ЕДИНСТВЕННАЯ точка доступа (спека S1 §7.6, §16).
//! - MANGADL_HOME (стенд E2E, D47) → файл `<accounts>/<user>/session`: стенд
//!   не пишет в настоящий Credential Manager пользователя;
//! - Windows → Credential Manager (сервис `MangaDL`, имя `<server>/<user>`);
//! - Android → Keystore-плагин S5 (пока ошибка);
//! - прочие desktop → файл, как под MANGADL_HOME.
use std::path::PathBuf;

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

#[cfg(windows)]
fn entry(server: &str, user: &str) -> Result<keyring::Entry, String> {
    keyring::Entry::new(SERVICE, &format!("{server}/{user}")).map_err(|e| e.to_string())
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
    #[cfg(not(windows))]
    {
        let _ = (server, SERVICE);
        Err("хранилище сессии на этой платформе — в S5 (Keystore)".into())
    }
}

pub fn load(server: &str, user: &str) -> Option<String> {
    if use_file() {
        return std::fs::read_to_string(file(user)?).ok();
    }
    #[cfg(windows)]
    return entry(server, user).ok()?.get_password().ok();
    #[cfg(not(windows))]
    {
        let _ = server;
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
    let _ = server;
}
