//! Автообновление (S4, D36): проверка через 10 с после старта и раз в сутки
//! (Rust-таймер — скрытый WebView2 тормозит JS-таймеры), установка в один
//! клик. Подпись проверяет плагин по pubkey из конфига сборки.

use std::sync::Mutex;
use std::time::Duration;

use serde::Serialize;
use tauri::{AppHandle, Emitter, Manager, State};
use tauri_plugin_updater::{Update, UpdaterExt};

use crate::device_config::DeviceState;

const FIRST_CHECK: Duration = Duration::from_secs(10);
const PERIOD: Duration = Duration::from_secs(24 * 60 * 60);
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
    pending: Mutex<Option<Update>>,
}

#[derive(Clone, Serialize)]
struct Progress {
    downloaded: u64,
    total: Option<u64>,
}

/// Есть ли куда и чем проверять: pubkey + хотя бы один endpoint (из конфига
/// или из переопределений стенда).
fn is_configured(
    cfg: Option<&serde_json::Value>,
    pubkey: Option<&str>,
    endpoint: Option<&str>,
) -> bool {
    let cfg_key = cfg
        .and_then(|c| c["pubkey"].as_str())
        .filter(|s| !s.is_empty());
    let cfg_ep = cfg
        .and_then(|c| c["endpoints"].as_array())
        .is_some_and(|a| !a.is_empty());
    (pubkey.is_some() || cfg_key.is_some()) && (endpoint.is_some() || cfg_ep)
}

/// Переопределения для стенда E2E — только в devtools-сборке.
fn overrides() -> (Option<String>, Option<String>) {
    if cfg!(feature = "devtools") {
        (
            std::env::var("MANGADL_UPDATE_PUBKEY").ok(),
            std::env::var("MANGADL_UPDATE_ENDPOINT").ok(),
        )
    } else {
        (None, None)
    }
}

fn configured(app: &AppHandle) -> bool {
    let (key, ep) = overrides();
    is_configured(
        app.config().plugins.0.get("updater"),
        key.as_deref(),
        ep.as_deref(),
    )
}

fn updater(app: &AppHandle) -> Result<tauri_plugin_updater::Updater, String> {
    let (key, ep) = overrides();
    let mut b = app.updater_builder();
    if let Some(ep) = ep {
        let url = ep
            .parse()
            .map_err(|e| format!("MANGADL_UPDATE_ENDPOINT: {e}"))?;
        b = b.endpoints(vec![url]).map_err(|e| e.to_string())?;
    }
    if let Some(key) = key {
        b = b.pubkey(key);
    }
    b.build().map_err(|e| e.to_string())
}

fn unix_now() -> u64 {
    std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .unwrap_or_default()
        .as_secs()
}

pub async fn check(app: &AppHandle) -> UpdateStatus {
    let state = app.state::<UpdaterState>();
    let mut st = UpdateStatus {
        current: app.package_info().version.to_string(),
        checked_at: Some(unix_now()),
        configured: configured(app),
        ..Default::default()
    };
    if !st.configured {
        st.error = Some(NOT_CONFIGURED.into());
    } else {
        match updater(app) {
            Err(e) => st.error = Some(e),
            Ok(u) => match u.check().await {
                Ok(Some(up)) => {
                    st.available = Some(up.version.clone());
                    st.notes = up.body.clone();
                    announce(app, &up.version);
                    *state.pending.lock().unwrap_or_else(|e| e.into_inner()) = Some(up);
                }
                Ok(None) => {}
                Err(e) => st.error = Some(format!("проверка обновлений не удалась: {e}")),
            },
        }
    }
    *state.status.lock().unwrap_or_else(|e| e.into_inner()) = st.clone();
    st
}

/// Событие фронту — всегда; уведомление — один раз на версию.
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
            body: "Обновить — в «О программе».".into(),
            route: Some("about".into()),
        },
    );
    if let Err(e) = dev.update(|c| c.update_notified = version.to_string()) {
        tracing::warn!(error = %e, "версия уведомления не сохранена");
    }
}

/// Состояние + фоновая проверка (кроме debug-профиля: dev-сборки не трогаем).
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

#[tauri::command]
pub fn update_status(app: AppHandle, state: State<'_, UpdaterState>) -> UpdateStatus {
    let mut st = state
        .status
        .lock()
        .unwrap_or_else(|e| e.into_inner())
        .clone();
    st.current = app.package_info().version.to_string();
    st.configured = configured(&app);
    st
}

#[tauri::command]
pub async fn update_check(app: AppHandle) -> UpdateStatus {
    check(&app).await
}

/// Скачать, проверить подпись и запустить установщик (passive). На Windows
/// установщик сам закрывает приложение и запускает новое.
#[tauri::command]
pub async fn update_install(app: AppHandle, state: State<'_, UpdaterState>) -> Result<(), String> {
    let up = state
        .pending
        .lock()
        .unwrap_or_else(|e| e.into_inner())
        .clone()
        .ok_or("Сначала проверьте обновления.")?;
    // Последний синк перед установкой (S1 §16): ≤ 15 с, без сети — пропуск.
    if let Err(e) = crate::account_hub::hub().flush().await {
        tracing::warn!(error = %e, "синк перед обновлением не удался");
    }
    let h = app.clone();
    let mut got: u64 = 0;
    up.download_and_install(
        move |chunk, total| {
            got += chunk as u64;
            let _ = h.emit(
                "update://progress",
                Progress {
                    downloaded: got,
                    total,
                },
            );
        },
        || {},
    )
    .await
    .map_err(|e| format!("обновление не установлено: {e}"))?;
    app.restart();
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn configured_needs_pubkey_and_endpoint() {
        let cfg = |v: serde_json::Value| is_configured(Some(&v), None, None);
        assert!(!cfg(serde_json::json!({"pubkey": "", "endpoints": []})));
        assert!(!cfg(serde_json::json!({"pubkey": "K", "endpoints": []})));
        assert!(cfg(
            serde_json::json!({"pubkey": "K", "endpoints": ["https://x/latest.json"]})
        ));
        assert!(!is_configured(None, None, None));
        // Переопределения стенда (devtools) закрывают пустой конфиг.
        assert!(is_configured(
            None,
            Some("K"),
            Some("http://127.0.0.1:8789/latest.json")
        ));
    }
}
