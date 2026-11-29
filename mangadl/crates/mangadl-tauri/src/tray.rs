//! Трей, закрытие окна в трей, выход и автозапуск (S4, D26, D43). Только ПК.
//! Окно стартует скрытым (tauri.windows.conf.json): `setup` показывает его,
//! если приложение запустил не автозапуск.

use std::sync::Mutex;

use serde::Serialize;
use tauri::menu::{Menu, MenuItem, PredefinedMenuItem};
use tauri::tray::{MouseButton, MouseButtonState, TrayIconBuilder, TrayIconEvent};
use tauri::{AppHandle, Emitter, Manager, State, WindowEvent};
use tauri_plugin_autostart::ManagerExt as _;
use tauri_plugin_dialog::{DialogExt, MessageDialogButtons};

use crate::device_config::DeviceState;

pub const AUTOSTART_ARG: &str = "--autostart";
const TRAY_ID: &str = "main";
const MAIN_WINDOW: &str = "main";

/// Что сейчас показывает трей: у TrayIcon нет геттеров, а debug-IPC и
/// `tray_set` должны это знать.
#[derive(Clone, Debug, Serialize)]
pub struct TrayUi {
    pub tray_visible: bool,
    pub tooltip: String,
}
static TRAY_UI: Mutex<TrayUi> = Mutex::new(TrayUi {
    tray_visible: true,
    tooltip: String::new(),
});

pub fn launched_by_autostart() -> bool {
    std::env::args().any(|a| a == AUTOSTART_ARG)
}

/// Имя значения в `HKCU\…\Run`. Стенд E2E (`MANGADL_HOME`) пишет своё, чтобы
/// не задеть автозапуск настоящей установки.
pub fn autostart_name() -> &'static str {
    if mangadl_core::tokens::home_override().is_some() {
        "MangaDL E2E"
    } else {
        "MangaDL"
    }
}

pub fn show_main(app: &AppHandle) {
    if let Some(w) = app.get_webview_window(MAIN_WINDOW) {
        let _ = w.unminimize();
        let _ = w.show();
        let _ = w.set_focus();
    }
}

fn set_tooltip(app: &AppHandle, text: &str) {
    let tip = if text.is_empty() {
        "MangaDL".to_string()
    } else {
        format!("MangaDL · {text}")
    };
    if let Some(t) = app.tray_by_id(TRAY_ID) {
        let _ = t.set_tooltip(Some(&tip));
    }
    TRAY_UI.lock().unwrap_or_else(|e| e.into_inner()).tooltip = tip;
}

fn set_tray_visible(app: &AppHandle, visible: bool) -> Result<(), String> {
    if let Some(t) = app.tray_by_id(TRAY_ID) {
        t.set_visible(visible).map_err(|e| e.to_string())?;
    }
    TRAY_UI
        .lock()
        .unwrap_or_else(|e| e.into_inner())
        .tray_visible = visible;
    Ok(())
}

/// Пункт меню трея (его же зовёт `tray_debug_click`).
fn handle_menu(app: &AppHandle, id: &str) {
    match id {
        "open" => show_main(app),
        // Проверку запускает фронт: он знает папку вывода (tracker_check_now).
        "check" => {
            let _ = app.emit("tray://check-now", ());
        }
        "quit" => request_quit(app),
        other => tracing::warn!(id = other, "неизвестный пункт меню трея"),
    }
}

pub fn setup(app: &tauri::App) -> tauri::Result<()> {
    let open = MenuItem::with_id(app, "open", "Открыть MangaDL", true, None::<&str>)?;
    let check = MenuItem::with_id(app, "check", "Проверить новые главы", true, None::<&str>)?;
    let sep = PredefinedMenuItem::separator(app)?;
    let quit = MenuItem::with_id(app, "quit", "Выход", true, None::<&str>)?;
    let menu = Menu::with_items(app, &[&open, &check, &sep, &quit])?;
    let mut builder = TrayIconBuilder::with_id(TRAY_ID)
        .tooltip("MangaDL")
        .menu(&menu)
        .show_menu_on_left_click(false)
        .on_menu_event(|app, e| handle_menu(app, e.id.as_ref()))
        .on_tray_icon_event(|tray, e| {
            if let TrayIconEvent::Click {
                button: MouseButton::Left,
                button_state: MouseButtonState::Up,
                ..
            } = e
            {
                show_main(tray.app_handle());
            }
        });
    if let Some(icon) = app.default_window_icon() {
        builder = builder.icon(icon.clone());
    }
    builder.build(app)?;
    set_tooltip(app.handle(), "");

    let tray_on = app.state::<DeviceState>().get().tray;
    if let Err(e) = set_tray_visible(app.handle(), tray_on) {
        tracing::warn!(error = %e, "видимость трея не выставлена");
    }
    // Автозапуск при включённом трее стартует молча; иначе окно видно сразу.
    if !(launched_by_autostart() && tray_on) {
        show_main(app.handle());
    }
    Ok(())
}

/// Закрытие главного окна: в трей (если включён) или выход. Остальные окна
/// (мост, вход на сайты) закрываются как обычно.
pub fn on_window_event(window: &tauri::Window, event: &WindowEvent) {
    let WindowEvent::CloseRequested { api, .. } = event else {
        return;
    };
    if window.label() != MAIN_WINDOW {
        return;
    }
    api.prevent_close();
    let app = window.app_handle();
    let st = app.state::<DeviceState>();
    if st.get().tray {
        let _ = window.hide();
        if !st.get().tray_hint_shown {
            crate::notify::show(
                app,
                &crate::notify::Note {
                    title: "MangaDL работает в трее".into(),
                    body:
                        "Загрузки и новые главы продолжают приходить. Выход — через значок в трее."
                            .into(),
                    route: None,
                },
            );
            if let Err(e) = st.update(|c| c.tray_hint_shown = true) {
                tracing::warn!(error = %e, "флаг подсказки трея не сохранён");
            }
        }
    } else {
        request_quit(app);
    }
}

/// Выход: при идущей скачке — нативный вопрос (недокачанная глава лежит в
/// `.part` и при следующем запуске качается заново).
pub fn request_quit(app: &AppHandle) {
    if !crate::commands::download_busy() {
        app.exit(0);
        return;
    }
    let handle = app.clone();
    app.dialog()
        .message("Идёт скачка. Выйти? Недокачанная глава не сохранится.")
        .title("MangaDL")
        .buttons(MessageDialogButtons::OkCancelCustom(
            "Выйти".into(),
            "Остаться".into(),
        ))
        .show(move |quit| {
            if quit {
                handle.exit(0);
            }
        });
}

#[tauri::command]
pub fn tray_get(state: State<'_, DeviceState>) -> bool {
    state.get().tray
}

#[tauri::command]
pub fn tray_set(
    app: AppHandle,
    state: State<'_, DeviceState>,
    enabled: bool,
) -> Result<(), String> {
    state.update(|c| c.tray = enabled)?;
    set_tray_visible(&app, enabled)
}

/// Подсказка значка: «качается: Берсерк 3/12» (пустая строка — просто «MangaDL»).
#[tauri::command]
pub fn tray_status(app: AppHandle, text: String) {
    set_tooltip(&app, &text);
}

#[tauri::command]
pub fn autostart_get(app: AppHandle) -> Result<bool, String> {
    app.autolaunch().is_enabled().map_err(|e| e.to_string())
}

#[tauri::command]
pub fn autostart_set(app: AppHandle, enabled: bool) -> Result<(), String> {
    let al = app.autolaunch();
    let res = if enabled { al.enable() } else { al.disable() };
    res.map_err(|e| format!("автозапуск не переключился: {e}"))
}

#[cfg(feature = "devtools")]
pub mod debug {
    //! Только для стенда E2E (CDP): состояние трея и нажатия без мыши.
    use super::*;

    #[derive(Serialize)]
    pub struct TrayDebugState {
        pub tray_visible: bool,
        pub tooltip: String,
        pub window_visible: bool,
    }

    #[tauri::command]
    pub fn tray_debug_state(app: AppHandle) -> TrayDebugState {
        let ui = TRAY_UI.lock().unwrap_or_else(|e| e.into_inner()).clone();
        TrayDebugState {
            tray_visible: ui.tray_visible,
            tooltip: ui.tooltip,
            window_visible: app
                .get_webview_window(MAIN_WINDOW)
                .and_then(|w| w.is_visible().ok())
                .unwrap_or(false),
        }
    }

    #[tauri::command]
    pub fn tray_debug_click(app: AppHandle, id: String) {
        handle_menu(&app, &id);
    }

    /// Как крестик окна: идёт через `on_window_event`.
    #[tauri::command]
    pub fn tray_debug_close(app: AppHandle) -> Result<(), String> {
        app.get_webview_window(MAIN_WINDOW)
            .ok_or("нет главного окна")?
            .close()
            .map_err(|e| e.to_string())
    }
}
