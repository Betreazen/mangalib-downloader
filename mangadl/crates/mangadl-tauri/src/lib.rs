//! IPC-слой Tauri: bootstrap приложения, команды основного UI (`commands`) +
//! dev-команды QA-панели за фичей `devtools`. Логика — в mangadl-core,
//! здесь обёртки под invoke. Контракт — docs/ARCHITECTURE.md («IPC»).

use mangadl_core::registry;
use serde::Serialize;

pub mod account_hub;
pub mod auth;
pub mod commands;
pub mod commands_s1;
// Перенос библиотеки при смене папки вывода — на всех платформах (чистая ФС).
pub mod library_move;
// Проверка входов на сайты (D65 п.4) — на всех платформах.
pub mod logins;
// Android: foreground-service на время скачки (S5 § 7).
#[cfg(target_os = "android")]
mod mobile_service;
pub mod session_store;

/// Команды IPC S1 (таблица «Формы IPC S1» в плане S1). Сверяется с
/// регистрацией контракт-тестом `s1_commands_are_registered`.
pub const S1_COMMANDS: [&str; 23] = [
    "auth_status",
    "auth_login",
    "auth_cancel",
    "auth_logout",
    "set_nick",
    "nick_check",
    "sync_now",
    "set_output_root",
    "import_v2_scan",
    "import_v2_apply",
    "import_v2_file",
    "history_push",
    "history_list",
    "history_remove",
    "history_clear",
    "settings_get",
    "settings_patch",
    "token_sources",
    "state_by_uid",
    "titles_without_dir",
    "state_patch_uid",
    "remove_bookmark_uid",
    "title_forget",
];

/// Чистый desktop-Chrome UA для вебвью логина и headless-моста. UA по умолчанию
/// у WebView2 несёт `Edg/…` и webview-маркер — Google блокирует OAuth в таких
/// вебвью (`disallowed_useragent`), а анти-бот страницы им же режут мост.
/// Живёт в корне: модули-потребители закрыты разными cfg (desktop / devtools).
/// Оба потребителя — только desktop: на Android константа была мёртвой и
/// валила clippy `-D warnings` под Android-целью.
#[cfg(desktop)]
pub(crate) const LOGIN_USER_AGENT: &str = "Mozilla/5.0 (Windows NT 10.0; Win64; x64) \
     AppleWebKit/537.36 (KHTML, like Gecko) Chrome/133.0.0.0 Safari/537.36";

// Окно входа на сайты (захват токенов из вебвью) — в релизе с v3 (D34):
// логины сайтов живут в аккаунте и синхронизируются.
// `desktop`: окно логина — второй вебвью, которого на Android нет (как мост);
// без гейта сборка с дефолтными фичами тащила на телефон нерабочую кнопку.
#[cfg(desktop)]
pub mod token_capture;

// Android + devtools: заглушки с теми же сигнатурами — пустой список прячет
// кнопки «Войти» в Настройках, а прямой вызов получает внятный отказ.
#[cfg(not(desktop))]
pub mod token_capture {
    #[tauri::command]
    pub fn login_sources() -> Vec<String> {
        Vec::new()
    }
    #[tauri::command]
    pub async fn open_login(_app: tauri::AppHandle, source_id: String) -> Result<(), String> {
        Err(format!(
            "Вход в {source_id} через окно логина доступен только на ПК."
        ))
    }
    #[tauri::command]
    pub fn token_found(_app: tauri::AppHandle, _token: String) -> Result<(), String> {
        Err("Захват токена доступен только на ПК.".into())
    }
}

// Headless-мост: webview-окно для mangahub (docs/ARCHITECTURE.md).
// НЕ за фичей devtools: это рабочий путь источника, а не инструмент отладки.
// Пока он был под devtools, релизная сборка (`--no-default-features`) молча
// оставалась без моста — mangahub не отдавал главы (а закрытый ныне newmanga
// не искал), и в dev-сборке это не воспроизводилось. Привязка к `desktop`: окно вебвью
// существует только там (на Android второго вебвью нет — см. ANDROID-BUILD.md).
#[cfg(desktop)]
pub mod headless_bridge;

// Настройки устройства (device.json, S4) — на всех платформах (install_id).
pub mod device_config;
// Устройства, инвентарь, автоскачка, удалённые команды (S4) — на всех платформах.
pub mod devices;
// Автоскачка по правилам устройства: подсказки трекера + клиентский таймер (S4).
pub mod autodl;

// Трей, автозапуск, уведомления, обновления — только ПК (S4). На мобиле
// одноимённые заглушки из одного файла, чтобы списки команд были общими.
#[cfg(desktop)]
pub mod notify;
#[cfg(desktop)]
pub mod tray;
#[cfg(not(desktop))]
#[path = "pc_stubs.rs"]
pub mod tray;
#[cfg(desktop)]
pub mod updater;
#[cfg(not(desktop))]
pub use tray as notify;
// Обновления APK (S5 § 9): собирается везде — тесты разбора latest.json идут
// в PR-гейте на ПК; командами `updater` модуль становится только на мобиле.
#[cfg_attr(desktop, allow(dead_code))]
pub mod mobile_updater;
#[cfg(not(desktop))]
pub use mobile_updater as updater;

#[cfg(feature = "devtools")]
pub use dev::RecordResponse;

/// Стартовые данные фронта: режим запуска, наличие devtools, реестр источников.
#[derive(Serialize)]
pub struct Bootstrap {
    pub mode: String,
    pub devtools: bool,
    /// Платформа. На телефоне часть возможностей недоступна физически (выбор
    /// папки — нет пути ФС за SAF; файловый экспорт/импорт — по той же причине).
    /// Фронт по этому флагу их прячет, а не показывает кнопками, которые
    /// отвечают «только на ПК».
    pub desktop: bool,
    pub sources: Vec<registry::SourceMeta>,
}

/// Режим запуска: `--mode site-test` или env `MANGADL_MODE=site-test`.
fn launch_mode() -> String {
    std::env::args()
        .skip_while(|a| a != "--mode")
        .nth(1)
        .or_else(|| std::env::var("MANGADL_MODE").ok())
        .unwrap_or_default()
}

/// Логика bootstrap отдельно от команды — её проверяет IPC-контракт-тест.
pub fn bootstrap_data() -> Bootstrap {
    Bootstrap {
        mode: launch_mode(),
        devtools: cfg!(feature = "devtools"),
        desktop: cfg!(desktop),
        sources: registry::source_meta(),
    }
}

// Команда приватная: pub-команда в корне lib.rs дублирует свой macro_export (E0255).
#[tauri::command]
fn app_bootstrap() -> Bootstrap {
    bootstrap_data()
}

#[cfg(feature = "devtools")]
mod dev {
    use mangadl_core::{devtools, record};
    use serde::Serialize;

    fn token_for(source_id: &str, use_token: bool) -> Option<String> {
        use_token
            .then(|| crate::account_hub::tokens().get(source_id).cloned())
            .flatten()
    }

    /// Headless-прогон pipeline источника — то же, что CLI `test-source`.
    #[tauri::command]
    pub async fn dev_run_site_test(
        source_id: String,
        query: String,
        use_token: bool,
        opts: devtools::TestOpts,
    ) -> devtools::SiteTestReport {
        tracing::debug!(ipc = "dev_run_site_test", source_id, query, "IPC-команда");
        devtools::run_site_test(&source_id, &query, token_for(&source_id, use_token), opts).await
    }

    /// Ответ «Save as fixture»: отчёт прогона + пути записанных файлов.
    #[derive(Serialize)]
    pub struct RecordResponse {
        pub report: devtools::SiteTestReport,
        pub saved: Vec<String>,
        pub error: Option<String>,
    }

    #[tauri::command]
    pub async fn dev_record(source_id: String, query: String, use_token: bool) -> RecordResponse {
        tracing::debug!(ipc = "dev_record", source_id, query, "IPC-команда");
        let dir = record::default_fixtures_dir();
        let (report, saved) =
            devtools::record_site(&source_id, &query, token_for(&source_id, use_token), &dir).await;
        match saved {
            Ok(paths) => RecordResponse {
                report,
                saved: paths.iter().map(|p| p.display().to_string()).collect(),
                error: None,
            },
            Err(e) => RecordResponse {
                report,
                saved: Vec::new(),
                error: Some(format!("ошибка записи фикстур: {e}")),
            },
        }
    }

    /// Вкладка «Здоровье источников» — то же, что CLI `doctor`.
    #[tauri::command]
    pub async fn dev_doctor() -> Vec<devtools::DoctorRow> {
        tracing::debug!(ipc = "dev_doctor", "IPC-команда");
        devtools::run_doctor(&crate::account_hub::tokens(), "naruto").await
    }
}

/// Логи для дебага GUI. Как в CLI: по умолчанию тихо (`warn`), `RUST_LOG=debug`
/// (или `RUST_LOG=mangadl_core=debug`) включает подробности из ядра. `try_init`
/// — чтобы не паниковать, если subscriber уже стоит (плагин/повторный вызов).
/// Видно при запуске из терминала (`cargo run -p mangadl-tauri`).
fn init_tracing() {
    use tracing_subscriber::{fmt, prelude::*, EnvFilter};
    let filter = EnvFilter::try_from_default_env().unwrap_or_else(|_| EnvFilter::new("warn"));
    let stderr_layer = fmt::layer()
        .with_writer(std::io::stderr)
        .with_target(false)
        .with_filter(filter);
    // Диагностический файл-лог: всегда debug по нашему коду, %TEMP%/mangadl.log
    // или `$MANGADL_HOME/mangadl.log` (E2E: свой у каждого экземпляра);
    // перезаписывается при старте. Помогает ловить зависания без терминала.
    let file_layer = std::fs::File::create(
        mangadl_core::tokens::home_override()
            .unwrap_or_else(std::env::temp_dir)
            .join("mangadl.log"),
    )
    .ok()
    .map(|f| {
        fmt::layer()
            .with_writer(std::sync::Mutex::new(f))
            .with_ansi(false)
            .with_filter(EnvFilter::new("mangadl_core=debug,mangadl_tauri_lib=debug"))
    });
    let _ = tracing_subscriber::registry()
        .with(stderr_layer)
        .with(file_layer)
        .try_init();
}

/// Собрать и запустить приложение. На desktop зовётся из `main`; на мобиле
/// `tauri::mobile_entry_point` делает её точкой входа Android/iOS (на desktop
/// атрибут — no-op). См. docs/ANDROID-BUILD.md.
/// Список команд для `generate_handler!`: общий для сборки с devtools и без,
/// dev-команды QA-панели добавляются аргументом.
macro_rules! handler {
    ($($extra:path),* $(,)?) => {
        tauri::generate_handler![
            app_bootstrap,
            commands::search_all,
            commands::enrich_title,
            commands::get_chapters,
            commands::download_chapters,
            commands::cancel_download,
            commands::pause_download,
            commands::list_tokens,
            commands::save_token,
            commands::clear_token,
            // D21: уйдут из UI вместе со старым Svelte-фронтом (S2).
            commands::tokens_export_blob,
            commands::tokens_import_blob,
            commands::default_output_dir,
            commands::disk_free,
            commands::pick_output_dir,
            commands::library_list,
            commands::library_title,
            commands::library_delete_title,
            library_move::library_move_plan,
            library_move::library_move,
            commands::reader_pages,
            commands::state_get,
            commands::state_patch,
            commands::remove_bookmark,
            commands::tracker_check_now,
            commands::tracker_status,
            commands::state_export,
            commands::state_import,
            commands::plan_restore,
            commands::top_get,
            commands::top_refresh,
            token_capture::login_sources,
            token_capture::open_login,
            token_capture::token_found,
            logins::login_check,
            logins::login_states,
            commands_s1::auth_status,
            commands_s1::auth_login,
            commands_s1::auth_cancel,
            commands_s1::auth_logout,
            commands_s1::set_nick,
            commands_s1::nick_check,
            commands_s1::sync_now,
            commands_s1::set_output_root,
            commands_s1::import_v2_scan,
            commands_s1::import_v2_apply,
            commands_s1::import_v2_file,
            commands_s1::history_push,
            commands_s1::history_list,
            commands_s1::history_remove,
            commands_s1::history_clear,
            commands_s1::settings_get,
            commands_s1::settings_patch,
            commands_s1::token_sources,
            commands_s1::state_by_uid,
            commands_s1::titles_without_dir,
            commands_s1::state_patch_uid,
            commands_s1::remove_bookmark_uid,
            commands_s1::title_forget,
            tray::tray_get,
            tray::tray_set,
            tray::tray_status,
            tray::autostart_get,
            tray::autostart_set,
            notify::notify_show,
            notify::notify_take_route,
            updater::update_status,
            updater::update_check,
            updater::update_install,
            devices::devices_list,
            devices::device_revoke,
            devices::inventory_all,
            devices::inventory_title,
            devices::autodl_rule_get,
            devices::autodl_rule_set,
            devices::autodl_title_get,
            devices::autodl_title_set,
            devices::remote_download,
            devices::remote_commands_sent,
            devices::remote_command_cancel,
            devices::remote_commands_pending,
            devices::remote_command_report,
            $($extra),*
        ]
    };
}

/// v3: папки аккаунтов, восстановление входа, фоновый синк, счёт паник (D38).
fn setup_account(app: &tauri::App) {
    use tauri::Manager;
    let hub = account_hub::hub();
    #[cfg(target_os = "android")]
    crate::session_store::set_app(app.handle().clone());
    hub.init_dirs(
        app.path().app_data_dir().ok(),
        app.path().app_config_dir().ok(),
    );
    if let Some(a) = account_hub::restore() {
        hub.set(Some(a));
    }
    let prev = std::panic::take_hook();
    std::panic::set_hook(Box::new(move |info| {
        account_hub::hub().reports.add(None, "panic", "panic");
        prev(info);
    }));
    account_hub::spawn_loop(app.handle().clone());
    account_hub::spawn_events();
}

/// Собрать и запустить приложение. На desktop зовётся из `main`; на мобиле
/// `tauri::mobile_entry_point` делает её точкой входа Android/iOS (на desktop
/// атрибут — no-op). См. docs/ANDROID-BUILD.md.
#[cfg_attr(mobile, tauri::mobile_entry_point)]
pub fn run() {
    init_tracing();
    let builder = tauri::Builder::default();
    #[cfg(desktop)]
    let builder = desktop_plugins(builder);
    // На мобиле трея нет: фокус окна только запускает внеочередной синк (D16).
    #[cfg(not(desktop))]
    let builder = builder.on_window_event(|window, event| {
        if let tauri::WindowEvent::Focused(true) = event {
            account_hub::hub().sync_soon();
            // Вернулись по нажатию на уведомление — открыть его экран (S5 § 7).
            use tauri::Manager;
            notify::on_resume(window.app_handle());
        }
    });
    let builder = builder
        .plugin(tauri_plugin_dialog::init())
        // Мобильный плагин S5: insets, Keystore, Credential Manager (на ПК — заглушки).
        .plugin(tauri_plugin_mangadl_mobile::init())
        .setup(setup_app);
    #[cfg(feature = "devtools")]
    let builder = builder.invoke_handler(handler![
        tray::debug::tray_debug_state,
        tray::debug::tray_debug_click,
        tray::debug::tray_debug_close,
        dev::dev_run_site_test,
        dev::dev_record,
        dev::dev_doctor
    ]);
    #[cfg(not(feature = "devtools"))]
    let builder = builder.invoke_handler(handler![]);

    builder
        .run(tauri::generate_context!())
        .expect("Tauri-приложение запускается");
}

/// Плагины ПК. Один экземпляр — первым: иначе ярлык при работающем в трее
/// процессе запустит второй над той же Library/ (DOWNLOAD_BUSY у каждого
/// свой). Стенд E2E запускает по экземпляру на «устройство» (MANGADL_HOME),
/// там плагин включает только MANGADL_SINGLE_INSTANCE=1 — для его же проверки.
#[cfg(desktop)]
fn desktop_plugins(builder: tauri::Builder<tauri::Wry>) -> tauri::Builder<tauri::Wry> {
    let single = mangadl_core::tokens::home_override().is_none()
        || std::env::var_os("MANGADL_SINGLE_INSTANCE").is_some();
    let builder = if single {
        builder.plugin(tauri_plugin_single_instance::init(|app, _args, _cwd| {
            tray::show_main(app)
        }))
    } else {
        builder
    };
    builder
        .plugin(
            tauri_plugin_autostart::Builder::new()
                .app_name(tray::autostart_name())
                .arg(tray::AUTOSTART_ARG)
                .build(),
        )
        .plugin(tauri_plugin_notification::init())
        .plugin(tauri_plugin_updater::Builder::new().build())
        // Системный браузер для входа через Google (S1).
        .plugin(tauri_plugin_opener::init())
        // Обработчик окна у Builder один: трей (S4) и синк по фокусу (S1, D16).
        .on_window_event(|window, event| {
            if let tauri::WindowEvent::Focused(true) = event {
                account_hub::hub().sync_soon();
            }
            tray::on_window_event(window, event);
        })
}

/// Единый setup (у Builder он один: второй `.setup` заменил бы первый).
fn setup_app(app: &mut tauri::App) -> Result<(), Box<dyn std::error::Error>> {
    use tauri::Manager;
    // Сервер обновил куки сессии (ReadManga ротирует remember-me) — сохраняем
    // туда же, где лежит токен; без этого каждый запрос сжигал бы вход.
    mangadl_core::session_jar::set_rotation_sink(account_hub::persist_rotation);
    // Мост доступен всем адаптерам через bridge::global() (registry не меняется).
    #[cfg(desktop)]
    mangadl_core::bridge::set_global(std::sync::Arc::new(headless_bridge::WebviewBridge::new(
        app.handle().clone(),
    )));
    // Android: каталог для tokens.json задаём явно. `directories` эту платформу
    // не знает, а `HOME` у процесса приложения не задан — без этого сохранение
    // токена падало с «нет домашней папки» (не работали ни ручная вставка, ни
    // перенос логинов). На desktop путь прежний, из ядра.
    #[cfg(not(desktop))]
    match app.path().app_config_dir() {
        Ok(dir) => mangadl_core::tokens::set_config_dir(dir),
        Err(e) => tracing::warn!(error = %e, "нет app-config-dir: логины не сохранятся"),
    }
    // E2E-стенд (tools/e2e --android): env в процесс приложения не передать,
    // поэтому стенд кладёт `<app_data>/e2e.env` (KEY=value по строкам) через
    // `adb shell run-as`. Только devtools-сборка; до первого IPC (реестр ещё
    // не собран). На Android app_data = activity.dataDir = cwd `run-as`.
    #[cfg(all(not(desktop), feature = "devtools"))]
    if let Ok(text) = app
        .path()
        .app_data_dir()
        .and_then(|d| Ok(std::fs::read_to_string(d.join("e2e.env"))?))
    {
        for (k, v) in text.lines().filter_map(|l| l.split_once('=')) {
            std::env::set_var(k.trim(), v.trim());
        }
    }
    app.manage(device_config::DeviceState::new(device_config::path(
        app.path().app_config_dir().ok(),
    )));
    #[cfg(desktop)]
    {
        tray::setup(app)?;
        notify::init(app);
        updater::init(app);
    }
    #[cfg(not(desktop))]
    updater::init(app);
    setup_account(app);
    logins::spawn_loop(app.handle().clone());
    devices::init(app.handle());
    autodl::init(app.handle());
    Ok(())
}
