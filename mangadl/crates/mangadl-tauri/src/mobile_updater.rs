//! Обновления APK на телефоне (спека S5 § 9). Tauri updater мобильные
//! платформы не поддерживает, поэтому читаем тот же `latest.json`, что и ПК,
//! запись `platforms["android-<arch>"]` = `{ url, version? }` (`version` — своя
//! у APK, иначе общая). «Обновить до X» открывает `url` в браузере, дальше
//! системная установка APK: поверх встанет только сборка с нашей подписью
//! (D62). Команды и `UpdateStatus` — те же, что у ПК (`updater.rs`), экран
//! «О программе» не меняется.
//!
//! Модуль собирается и на ПК — ради тестов разбора в PR-гейте; командами
//! `updater` он становится только на мобиле (lib.rs).

use std::sync::Mutex;
use std::time::Duration;

use serde::Serialize;
use tauri::{AppHandle, Emitter, Manager};

use crate::device_config::DeviceState;

const FIRST_CHECK: Duration = Duration::from_secs(10);
const PERIOD: Duration = Duration::from_secs(24 * 60 * 60);
const TIMEOUT: Duration = Duration::from_secs(20);
const NOT_CONFIGURED: &str = "Обновления в этой сборке не настроены.";

#[derive(Clone, Debug, Default, Serialize)]
pub struct UpdateStatus {
    pub current: String,
    pub available: Option<String>,
    pub notes: Option<String>,
    pub checked_at: Option<u64>,
    pub error: Option<String>,
    pub configured: bool,
}

#[derive(Default)]
pub struct UpdaterState {
    status: Mutex<UpdateStatus>,
    /// Ссылка на APK найденной версии — для «Обновить».
    url: Mutex<Option<String>>,
}

/// Найденное обновление.
#[derive(Debug, PartialEq)]
struct Found {
    version: String,
    url: String,
    notes: Option<String>,
}

/// Ключ записи в `platforms`: `android-aarch64` (телефон), `android-x86_64` (эмулятор).
fn platform_key() -> String {
    format!("android-{}", std::env::consts::ARCH)
}

/// Разбор `latest.json`: есть ли для `key` версия новее `current`.
/// Нет записи платформы — `Ok(None)` (APK ещё не выкладывали).
fn pick(manifest: &serde_json::Value, key: &str, current: &str) -> Result<Option<Found>, String> {
    let Some(entry) = manifest["platforms"].get(key) else {
        return Ok(None);
    };
    let url = entry["url"]
        .as_str()
        .filter(|u| u.starts_with("https://") || u.starts_with("http://"))
        .ok_or_else(|| format!("latest.json: у {key} нет ссылки http(s)"))?;
    let version = entry["version"]
        .as_str()
        .or(manifest["version"].as_str())
        .ok_or("latest.json: нет версии")?;
    let parse = |v: &str| semver::Version::parse(v.trim_start_matches('v'));
    let remote = parse(version).map_err(|e| format!("latest.json: версия «{version}»: {e}"))?;
    let local = parse(current).map_err(|e| format!("версия приложения «{current}»: {e}"))?;
    Ok((remote > local).then(|| Found {
        version: remote.to_string(),
        url: url.to_string(),
        notes: manifest["notes"].as_str().map(String::from),
    }))
}

/// Endpoint `latest.json`: переопределение стенда (devtools) или конфиг сборки.
fn endpoint(app: &AppHandle) -> Option<String> {
    let over = cfg!(feature = "devtools")
        .then(|| std::env::var("MANGADL_UPDATE_ENDPOINT").ok())
        .flatten();
    over.or_else(|| {
        app.config().plugins.0.get("updater")?["endpoints"][0]
            .as_str()
            .map(String::from)
    })
}

fn unix_now() -> u64 {
    std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .unwrap_or_default()
        .as_secs()
}

async fn fetch(url: &str) -> Result<serde_json::Value, String> {
    // Общая заготовка: на Android в ней вшитые корни TLS; голый builder reqwest
    // 0.13 берёт rustls-platform-verifier и паникует без JNI-инициализации.
    let resp = mangadl_core::http::client_builder()
        .timeout(TIMEOUT)
        .build()
        .map_err(|e| e.to_string())?
        .get(url)
        .send()
        .await
        .and_then(|r| r.error_for_status())
        .map_err(|e| {
            // Цепочка причин: «error sending request» без неё не диагностируется.
            let mut text = e.to_string();
            let mut src = std::error::Error::source(&e);
            while let Some(c) = src {
                text = format!("{text}: {c}");
                src = c.source();
            }
            format!("проверка обновлений не удалась: {text}")
        })?;
    resp.json()
        .await
        .map_err(|e| format!("latest.json не разобран: {e}"))
}

pub async fn check(app: &AppHandle) -> UpdateStatus {
    let current = app.package_info().version.to_string();
    let ep = endpoint(app);
    let mut st = UpdateStatus {
        current: current.clone(),
        checked_at: Some(unix_now()),
        configured: ep.is_some(),
        ..Default::default()
    };
    let found = match ep {
        None => Err(NOT_CONFIGURED.to_string()),
        Some(ep) => match fetch(&ep).await {
            Ok(m) => pick(&m, &platform_key(), &current),
            Err(e) => Err(e),
        },
    };
    let state = app.state::<UpdaterState>();
    match found {
        Ok(Some(f)) => {
            st.available = Some(f.version.clone());
            st.notes = f.notes;
            announce(app, &f.version);
            *state.url.lock().unwrap_or_else(|e| e.into_inner()) = Some(f.url);
        }
        Ok(None) => {}
        Err(e) => st.error = Some(e),
    }
    *state.status.lock().unwrap_or_else(|e| e.into_inner()) = st.clone();
    st
}

/// Событие фронту — всегда; уведомление — один раз на версию (как ПК).
fn announce(app: &AppHandle, version: &str) {
    let _ = app.emit(
        "update://available",
        serde_json::json!({ "version": version }),
    );
    let dev = app.state::<DeviceState>();
    if dev.get().update_notified == version {
        return;
    }
    crate::notify::show(
        app,
        &crate::notify::Note {
            title: format!("Доступна версия {version}"),
            body: "Обновить — в Настройках, «О программе».".into(),
            route: Some("about".into()),
        },
    );
    if let Err(e) = dev.update(|c| c.update_notified = version.to_string()) {
        tracing::warn!(error = %e, "версия уведомления не сохранена");
    }
}

/// Состояние + фоновая проверка через 10 с и раз в сутки (не в debug-профиле).
pub fn init(app: &tauri::App) {
    app.manage(UpdaterState::default());
    if cfg!(debug_assertions) {
        return;
    }
    let handle = app.handle().clone();
    tauri::async_runtime::spawn(async move {
        tokio::time::sleep(FIRST_CHECK).await;
        loop {
            let st = check(&handle).await;
            if let Some(e) = st.error.filter(|_| st.configured) {
                tracing::warn!(error = %e, "фоновая проверка обновлений");
            }
            tokio::time::sleep(PERIOD).await;
        }
    });
}

#[cfg(not(desktop))]
// на ПК одноимённые команды — updater.rs (макросы в корне крейта)
#[tauri::command]
pub fn update_status(app: AppHandle, state: tauri::State<'_, UpdaterState>) -> UpdateStatus {
    let mut st = state
        .status
        .lock()
        .unwrap_or_else(|e| e.into_inner())
        .clone();
    st.current = app.package_info().version.to_string();
    st.configured = endpoint(&app).is_some();
    st
}

#[cfg(not(desktop))]
// на ПК одноимённые команды — updater.rs (макросы в корне крейта)
#[tauri::command]
pub async fn update_check(app: AppHandle) -> UpdateStatus {
    check(&app).await
}

/// Открыть ссылку на APK в браузере; установку ведёт система.
#[cfg(not(desktop))]
// на ПК одноимённые команды — updater.rs (макросы в корне крейта)
#[tauri::command]
pub async fn update_install(
    app: AppHandle,
    state: tauri::State<'_, UpdaterState>,
) -> Result<(), String> {
    let url = state
        .url
        .lock()
        .unwrap_or_else(|e| e.into_inner())
        .clone()
        .ok_or("Сначала проверьте обновления.")?;
    // Последний синк до ухода в браузер и переустановки (S1 §16).
    if let Err(e) = crate::account_hub::hub().flush().await {
        tracing::warn!(error = %e, "синк перед обновлением не удался");
    }
    tauri_plugin_mangadl_mobile::open_browser(&app, &url)
        .map_err(|e| format!("не удалось открыть ссылку на APK: {e}"))
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    const KEY: &str = "android-aarch64";

    #[test]
    fn newer_apk_version_found() {
        let m = json!({
            "version": "0.3.1", "notes": "исправления",
            "platforms": { KEY: { "url": "https://x/MangaDL-0.3.2.apk", "version": "0.3.2" } }
        });
        let f = pick(&m, KEY, "0.3.1").unwrap().unwrap();
        assert_eq!(f.version, "0.3.2");
        assert_eq!(f.url, "https://x/MangaDL-0.3.2.apk");
        assert_eq!(f.notes.as_deref(), Some("исправления"));
    }

    #[test]
    fn same_or_older_version_is_not_an_update() {
        let m = json!({ "version": "0.3.1", "platforms": { KEY: { "url": "https://x/a.apk" } } });
        assert_eq!(pick(&m, KEY, "0.3.1").unwrap(), None);
        assert_eq!(pick(&m, KEY, "0.4.0").unwrap(), None);
        // Версии без записи у APK берутся общие; «v» в начале допускается.
        let m = json!({ "version": "v0.4.0", "platforms": { KEY: { "url": "https://x/a.apk" } } });
        assert_eq!(pick(&m, KEY, "0.3.1").unwrap().unwrap().version, "0.4.0");
    }

    #[test]
    fn no_android_entry_means_no_update() {
        let m = json!({ "version": "9.9.9", "platforms": { "windows-x86_64": { "url": "https://x/a.exe" } } });
        assert_eq!(pick(&m, KEY, "0.3.1").unwrap(), None);
    }

    #[test]
    fn bad_entry_is_an_error() {
        let no_url =
            json!({ "version": "9.9.9", "platforms": { KEY: { "url": "file:///sdcard/a.apk" } } });
        assert!(pick(&no_url, KEY, "0.3.1").unwrap_err().contains("http"));
        let bad_ver =
            json!({ "version": "свежая", "platforms": { KEY: { "url": "https://x/a.apk" } } });
        assert!(pick(&bad_ver, KEY, "0.3.1").is_err());
    }
}
