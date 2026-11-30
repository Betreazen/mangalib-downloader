//! Мобильный плагин MangaDL (спека S5 § 3). Kotlin-часть — `android/`.
//!
//! - IPC-команды фронта: `insets` (в Android WebView `env(safe-area-inset-*)`
//!   даёт нули), `open_url` (внешний браузер).
//! - Rust-API для S1 (не IPC — токены не должны быть доступны JS):
//!   [`session_save`]/[`session_load`]/[`session_clear`] — сессия сервера в
//!   Android Keystore (§ 4.2); [`google_sign_in`] — ID-токен через Credential
//!   Manager (§ 4.1).
//! - Пробы для E2E-стенда: `session_selftest`, `google_sign_in_probe` —
//!   проверяют путь до Kotlin и обратно, секретов наружу не отдают.
//!
//! На ПК команды отвечают заглушками, Rust-API — ошибкой «только Android».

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
    use serde::de::DeserializeOwned;
    use serde::Serialize;
    use tauri::plugin::PluginHandle;
    use tauri::{AppHandle, Manager, Runtime};

    pub struct Mobile<R: Runtime>(pub PluginHandle<R>);

    /// Вызов Kotlin-команды. Блокирует поток до ответа — из async-кода звать
    /// через `spawn_blocking` (вход ждёт пользователя).
    pub fn call<R: Runtime, T: DeserializeOwned>(
        app: &AppHandle<R>,
        cmd: &str,
        payload: impl Serialize,
    ) -> Result<T, String> {
        app.state::<Mobile<R>>()
            .0
            .run_mobile_plugin(cmd, payload)
            .map_err(|e| e.to_string())
    }
}

#[cfg(not(target_os = "android"))]
fn only_android<T>() -> Result<T, String> {
    Err("доступно только на Android".into())
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
struct SessionArgs<'a> {
    key: &'a str,
    #[serde(skip_serializing_if = "Option::is_none")]
    value: Option<&'a str>,
}

#[derive(Deserialize)]
struct SessionValue {
    value: Option<String>,
}

/// Сохранить сессию сервера под ключом (S1: `<server>/<user>`).
pub fn session_save<R: Runtime>(app: &AppHandle<R>, key: &str, value: &str) -> Result<(), String> {
    #[cfg(target_os = "android")]
    return android::call(
        app,
        "sessionSet",
        SessionArgs {
            key,
            value: Some(value),
        },
    );
    #[cfg(not(target_os = "android"))]
    {
        let _ = (
            app,
            SessionArgs {
                key,
                value: Some(value),
            },
        );
        only_android()
    }
}

/// Прочитать сессию; `None` — нет или ключ Keystore пересоздан (нужен вход).
pub fn session_load<R: Runtime>(app: &AppHandle<R>, key: &str) -> Result<Option<String>, String> {
    #[cfg(target_os = "android")]
    return android::call::<R, SessionValue>(app, "sessionGet", SessionArgs { key, value: None })
        .map(|v| v.value);
    #[cfg(not(target_os = "android"))]
    {
        let _ = (app, key, SessionValue { value: None }.value);
        only_android()
    }
}

/// Удалить сессию (выход из аккаунта).
pub fn session_clear<R: Runtime>(app: &AppHandle<R>, key: &str) -> Result<(), String> {
    #[cfg(target_os = "android")]
    return android::call(app, "sessionClear", SessionArgs { key, value: None });
    #[cfg(not(target_os = "android"))]
    {
        let _ = (app, key);
        only_android()
    }
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
struct SignInArgs<'a> {
    server_client_id: &'a str,
    #[serde(skip_serializing_if = "Option::is_none")]
    nonce: Option<&'a str>,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct SignInResult {
    id_token: String,
}

/// Вход через Google (Credential Manager, кнопка «Sign in with Google»).
/// `server_client_id` — **Web** client ID: у ID-токена `aud` = он (спека § 4.1).
/// Блокирует поток до выбора аккаунта — звать из `spawn_blocking`.
/// Ошибки: «вход отменён», «нет аккаунта Google на устройстве», `<тип>: <текст>`.
pub fn google_sign_in<R: Runtime>(
    app: &AppHandle<R>,
    server_client_id: &str,
    nonce: Option<&str>,
) -> Result<String, String> {
    let args = SignInArgs {
        server_client_id,
        nonce,
    };
    #[cfg(target_os = "android")]
    return android::call::<R, SignInResult>(app, "googleSignIn", args).map(|r| r.id_token);
    #[cfg(not(target_os = "android"))]
    {
        let _ = (app, args, |r: SignInResult| r.id_token);
        only_android()
    }
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
struct ServiceArgs<'a> {
    #[serde(skip_serializing_if = "Option::is_none")]
    title: Option<&'a str>,
    text: &'a str,
    /// 0..100; -1 — неизвестно (полоса «бегает»).
    progress: i32,
}

fn service_call<R: Runtime>(
    app: &AppHandle<R>,
    cmd: &str,
    args: ServiceArgs,
) -> Result<(), String> {
    #[cfg(target_os = "android")]
    return android::call(app, cmd, args);
    #[cfg(not(target_os = "android"))]
    {
        let _ = (app, cmd, args);
        only_android()
    }
}

/// Foreground-service на время очереди скачки (спека § 7): постоянное
/// уведомление «title · text» с прогрессом. Скачка остаётся в Rust; сервис
/// только не даёт системе убить процесс, пока приложение свёрнуто.
pub fn download_service_start<R: Runtime>(
    app: &AppHandle<R>,
    title: &str,
    text: &str,
) -> Result<(), String> {
    let args = ServiceArgs {
        title: Some(title),
        text,
        progress: -1,
    };
    service_call(app, "downloadServiceStart", args)
}

/// Обновить текст и прогресс (0..100, `None` — неизвестно).
pub fn download_service_update<R: Runtime>(
    app: &AppHandle<R>,
    text: &str,
    progress: Option<u8>,
) -> Result<(), String> {
    let args = ServiceArgs {
        title: None,
        text,
        progress: progress.map_or(-1, i32::from),
    };
    service_call(app, "downloadServiceUpdate", args)
}

/// Уведомление-событие (новые главы, обновление; спека § 7). `route` — экран
/// по нажатию (формат `notify://open` ПК), его потом отдаёт [`take_route`].
/// Без разрешения POST_NOTIFICATIONS Android уведомление молча не покажет.
pub fn notify<R: Runtime>(
    app: &AppHandle<R>,
    title: &str,
    body: &str,
    route: Option<&str>,
) -> Result<(), String> {
    #[derive(Serialize)]
    struct NotifyArgs<'a> {
        title: &'a str,
        text: &'a str,
        #[serde(skip_serializing_if = "Option::is_none")]
        route: Option<&'a str>,
    }
    let args = NotifyArgs {
        title,
        text: body,
        route,
    };
    #[cfg(target_os = "android")]
    return android::call(app, "notify", args);
    #[cfg(not(target_os = "android"))]
    {
        let _ = (app, args);
        only_android()
    }
}

/// Маршрут нажатого уведомления (один раз; `None` — нажатия не было).
/// Блокирует поток до ответа Kotlin — не звать с главного потока.
pub fn take_route<R: Runtime>(app: &AppHandle<R>) -> Result<Option<String>, String> {
    #[cfg(target_os = "android")]
    {
        #[derive(serde::Deserialize)]
        struct Taken {
            route: Option<String>,
        }
        android::call::<R, Taken>(app, "takeRoute", ()).map(|t| t.route)
    }
    #[cfg(not(target_os = "android"))]
    {
        let _ = app;
        Ok(None)
    }
}

/// Остановить сервис; непустой `summary` — итоговое уведомление.
pub fn download_service_stop<R: Runtime>(app: &AppHandle<R>, summary: &str) -> Result<(), String> {
    let args = ServiceArgs {
        title: None,
        text: summary,
        progress: -1,
    };
    service_call(app, "downloadServiceStop", args)
}

/// Спросить разрешение на уведомления (Android 13+), если ещё не дано.
/// → `true`, если разрешено (встроенная команда Tauri по алиасу «notifications»).
pub fn request_notification_permission<R: Runtime>(app: &AppHandle<R>) -> Result<bool, String> {
    #[cfg(target_os = "android")]
    {
        #[derive(Serialize)]
        struct Req {
            permissions: [&'static str; 1],
        }
        #[derive(Deserialize)]
        struct Resp {
            notifications: Option<String>,
        }
        let req = Req {
            permissions: ["notifications"],
        };
        let r: Resp = android::call(app, "requestPermissions", req)?;
        Ok(r.notifications.as_deref() == Some("granted"))
    }
    #[cfg(not(target_os = "android"))]
    {
        let _ = app;
        Ok(true) // ПК: разрешения на уведомления нет
    }
}

/// Общая папка (спека § 8): есть ли «Доступ ко всем файлам» и где папка MangaDL.
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct StorageStatus {
    pub all_files: bool,
    pub shared_dir: String,
}

pub fn storage_status<R: Runtime>(app: &AppHandle<R>) -> Result<StorageStatus, String> {
    #[cfg(target_os = "android")]
    return android::call(app, "storageStatus", ());
    #[cfg(not(target_os = "android"))]
    {
        let _ = app;
        only_android()
    }
}

/// Открыть системный экран «Доступ ко всем файлам»; результат — повторным
/// [`storage_status`] (экран не возвращает ответа).
pub fn storage_request_all_files<R: Runtime>(app: &AppHandle<R>) -> Result<(), String> {
    #[cfg(target_os = "android")]
    return android::call(app, "storageRequestAllFiles", ());
    #[cfg(not(target_os = "android"))]
    {
        let _ = app;
        only_android()
    }
}

/// IPC-обёртки с теми же именами, что у Rust-API (имя команды = имя функции).
mod cmd {
    use super::StorageStatus;
    use tauri::{AppHandle, Runtime};

    #[tauri::command]
    pub async fn storage_status<R: Runtime>(app: AppHandle<R>) -> Result<StorageStatus, String> {
        super::storage_status(&app)
    }

    #[tauri::command]
    pub async fn storage_request_all_files<R: Runtime>(app: AppHandle<R>) -> Result<(), String> {
        super::storage_request_all_files(&app)
    }
}

#[tauri::command]
async fn insets<R: Runtime>(app: AppHandle<R>) -> Result<Insets, String> {
    #[cfg(target_os = "android")]
    return android::call(&app, "insets", ());
    #[cfg(not(target_os = "android"))]
    {
        let _ = app;
        Ok(Insets::default()) // ПК: системных отступов нет
    }
}

#[tauri::command]
async fn open_url<R: Runtime>(app: AppHandle<R>, url: String) -> Result<(), String> {
    open_browser(&app, &url)
}

/// Открыть http(s)-ссылку во внешнем браузере (Android). Блокирует поток до
/// ответа Kotlin — не звать с главного потока.
pub fn open_browser<R: Runtime>(app: &AppHandle<R>, url: &str) -> Result<(), String> {
    if !(url.starts_with("https://") || url.starts_with("http://")) {
        return Err(format!("открываются только http(s)-ссылки: {url}"));
    }
    #[cfg(target_os = "android")]
    {
        #[derive(Serialize)]
        struct OpenUrl<'a> {
            url: &'a str,
        }
        android::call(app, "openUrl", OpenUrl { url })
    }
    #[cfg(not(target_os = "android"))]
    {
        // ponytail: на ПК ссылки открывает tauri-plugin-opener (S1); здесь не дублируем.
        let _ = app;
        Err("open_url плагина — только Android".into())
    }
}

/// Проба Keystore для стенда: записать → прочитать → удалить свой ключ.
/// Наружу — только «сошлось или нет».
#[tauri::command]
async fn session_selftest<R: Runtime>(app: AppHandle<R>) -> Result<bool, String> {
    const KEY: &str = "__e2e_selftest__";
    let probe = format!("probe-{}", std::process::id());
    session_save(&app, KEY, &probe)?;
    let back = session_load(&app, KEY)?;
    session_clear(&app, KEY)?;
    let gone = session_load(&app, KEY)?.is_none();
    Ok(back.as_deref() == Some(probe.as_str()) && gone)
}

/// Проба входа для стенда: доходит ли вызов до Credential Manager. Токен не
/// возвращается — только "ok" или текст ошибки (с фиктивным client ID на
/// эмуляторе ждём ошибку конфигурации/отсутствия аккаунта, а не падение).
#[tauri::command]
async fn google_sign_in_probe<R: Runtime>(
    app: AppHandle<R>,
    server_client_id: String,
) -> Result<String, String> {
    tauri::async_runtime::spawn_blocking(move || {
        match google_sign_in(&app, &server_client_id, Some("e2e-nonce")) {
            Ok(_) => "ok".to_string(),
            Err(e) => e,
        }
    })
    .await
    .map_err(|e| e.to_string())
}

/// Проба сервиса скачки для стенда: `action` = "start" | "stop".
#[tauri::command]
async fn download_service_probe<R: Runtime>(
    app: AppHandle<R>,
    action: String,
    text: String,
) -> Result<(), String> {
    match action.as_str() {
        "start" => download_service_start(&app, "MangaDL E2E", &text),
        "stop" => download_service_stop(&app, &text),
        other => Err(format!("неизвестное действие: {other}")),
    }
}

/// Регистрация: `builder.plugin(tauri_plugin_mangadl_mobile::init())`.
pub fn init<R: Runtime>() -> TauriPlugin<R> {
    Builder::new("mangadl-mobile")
        .invoke_handler(tauri::generate_handler![
            insets,
            open_url,
            session_selftest,
            google_sign_in_probe,
            download_service_probe,
            cmd::storage_status,
            cmd::storage_request_all_files
        ])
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
