//! Мобильный плагин MangaDL (спека S5 § 3). Сейчас — каркас: системные
//! отступы (в Android WebView `env(safe-area-inset-*)` даёт нули) и открытие
//! ссылки во внешнем браузере. Дальше сюда же — сессия в Keystore,
//! foreground-service скачки, доступ к общей папке.

use serde::{Deserialize, Serialize};
use tauri::plugin::{Builder, TauriPlugin};
use tauri::{AppHandle, Runtime};

/// Системные отступы в CSS-пикселях (dp): статус-бар, жестовая панель, вырез.
#[derive(Debug, Clone, Copy, Default, PartialEq, Serialize, Deserialize)]
pub struct Insets {
    pub top: f64,
    pub bottom: f64,
    pub left: f64,
    pub right: f64,
}

#[cfg(target_os = "android")]
mod android {
    use serde::Serialize;
    use tauri::plugin::PluginHandle;
    use tauri::Runtime;

    pub struct Mobile<R: Runtime>(pub PluginHandle<R>);

    #[derive(Serialize)]
    pub struct OpenUrl<'a> {
        pub url: &'a str,
    }
}

#[tauri::command]
async fn insets<R: Runtime>(app: AppHandle<R>) -> Result<Insets, String> {
    #[cfg(target_os = "android")]
    {
        use tauri::Manager;
        app.state::<android::Mobile<R>>()
            .0
            .run_mobile_plugin("insets", ())
            .map_err(|e| e.to_string())
    }
    #[cfg(not(target_os = "android"))]
    {
        let _ = app;
        Ok(Insets::default()) // ПК: системных отступов нет
    }
}

#[tauri::command]
async fn open_url<R: Runtime>(app: AppHandle<R>, url: String) -> Result<(), String> {
    if !(url.starts_with("https://") || url.starts_with("http://")) {
        return Err(format!("открываются только http(s)-ссылки: {url}"));
    }
    #[cfg(target_os = "android")]
    {
        use tauri::Manager;
        app.state::<android::Mobile<R>>()
            .0
            .run_mobile_plugin::<()>("openUrl", android::OpenUrl { url: &url })
            .map_err(|e| e.to_string())
    }
    #[cfg(not(target_os = "android"))]
    {
        // ponytail: на ПК ссылки открывает tauri-plugin-opener (S1); здесь не дублируем.
        let _ = app;
        Err("open_url плагина — только Android".into())
    }
}

/// Регистрация: `builder.plugin(tauri_plugin_mangadl_mobile::init())`.
pub fn init<R: Runtime>() -> TauriPlugin<R> {
    Builder::new("mangadl-mobile")
        .invoke_handler(tauri::generate_handler![insets, open_url])
        .setup(|_app, _api| {
            #[cfg(target_os = "android")]
            {
                use tauri::Manager;
                let handle = _api.register_android_plugin("dev.mangadl.mobile", "MobilePlugin")?;
                _app.manage(android::Mobile(handle));
            }
            Ok(())
        })
        .build()
}
