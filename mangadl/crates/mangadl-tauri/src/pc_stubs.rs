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
    /// Экран по нажатию — формат `notify://open` ПК ("title:<uid>", "about", "/…").
    #[serde(default)]
    pub route: Option<String>,
}

/// Уведомление-событие через мобильный плагин (спека S5 § 7). Отдельный поток:
/// вызов Kotlin блокирует до ответа, а sync-команды Tauri идут на главном потоке.
pub fn show(app: &tauri::AppHandle, note: &Note) {
    let app = app.clone();
    let (title, body, route) = (note.title.clone(), note.body.clone(), note.route.clone());
    std::thread::spawn(move || {
        if let Err(e) = tauri_plugin_mangadl_mobile::notify(&app, &title, &body, route.as_deref()) {
            tracing::warn!(error = %e, "уведомление не показано");
        }
    });
}

// Нажатие на уведомление → тот же `notify://open {route}`, что на ПК (общий фронт).
// Живое приложение: маршрут забираем при возврате в окно (фокус) и шлём событие.
// Холодный старт: фронт ещё не слушает — маршрут ждёт его `notify_take_route`.
static FRONT_READY: std::sync::atomic::AtomicBool = std::sync::atomic::AtomicBool::new(false);
static PENDING_ROUTE: std::sync::Mutex<Option<String>> = std::sync::Mutex::new(None);

/// Приложение снова на экране (фокус окна): было ли нажатие на уведомление.
pub fn on_resume(app: &tauri::AppHandle) {
    use tauri::Emitter;
    let app = app.clone();
    std::thread::spawn(
        move || match tauri_plugin_mangadl_mobile::take_route(&app) {
            Ok(Some(route)) if FRONT_READY.load(std::sync::atomic::Ordering::SeqCst) => {
                let _ = app.emit("notify://open", serde_json::json!({ "route": route }));
            }
            Ok(Some(route)) => {
                *PENDING_ROUTE.lock().unwrap_or_else(|e| e.into_inner()) = Some(route)
            }
            Ok(None) => {}
            Err(e) => tracing::warn!(error = %e, "маршрут уведомления не прочитан"),
        },
    );
}

/// Фронт поднялся и слушает `notify://open`: отдать маршрут холодного старта.
#[tauri::command]
pub async fn notify_take_route(app: tauri::AppHandle) -> Option<String> {
    FRONT_READY.store(true, std::sync::atomic::Ordering::SeqCst);
    let pending = PENDING_ROUTE
        .lock()
        .unwrap_or_else(|e| e.into_inner())
        .take();
    pending.or_else(|| tauri_plugin_mangadl_mobile::take_route(&app).ok().flatten())
}

#[tauri::command]
pub fn notify_show(app: tauri::AppHandle, note: Note) {
    show(&app, &note);
}
