//! IPC-слой Tauri: bootstrap приложения, команды основного UI (`commands`) +
//! dev-команды QA-панели за фичей `devtools`. Логика — в mangadl-core,
//! здесь обёртки под invoke. Контракт — docs/ARCHITECTURE.md («IPC»).

use mangadl_core::registry;
use serde::Serialize;

pub mod commands;

// Захват токенов из вебвью логина — dev-инструмент, за той же фичей.
#[cfg(feature = "devtools")]
pub mod token_capture;

// Headless-мост: webview-окно для mangahub/newmanga (docs/ARCHITECTURE.md).
#[cfg(feature = "devtools")]
pub mod headless_bridge;

#[cfg(feature = "devtools")]
pub use dev::RecordResponse;

/// Стартовые данные фронта: режим запуска, наличие devtools, реестр источников.
#[derive(Serialize)]
pub struct Bootstrap {
    pub mode: String,
    pub devtools: bool,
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
    use mangadl_core::{devtools, record, tokens};
    use serde::Serialize;

    fn token_for(source_id: &str, use_token: bool) -> Option<String> {
        use_token
            .then(|| tokens::load_tokens().get(source_id).cloned())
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
        devtools::run_doctor(&tokens::load_tokens(), "naruto").await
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
    // (перезаписывается при старте). Помогает ловить зависания без терминала.
    let file_layer = std::fs::File::create(std::env::temp_dir().join("mangadl.log"))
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
#[cfg_attr(mobile, tauri::mobile_entry_point)]
pub fn run() {
    init_tracing();
    let builder = tauri::Builder::default().plugin(tauri_plugin_dialog::init());
    #[cfg(feature = "devtools")]
    let builder = builder.invoke_handler(tauri::generate_handler![
        app_bootstrap,
        commands::search_all,
        commands::enrich_title,
        commands::get_chapters,
        commands::download_chapters,
        commands::cancel_download,
        commands::list_tokens,
        commands::save_token,
        commands::clear_token,
        commands::default_output_dir,
        commands::pick_output_dir,
        commands::library_list,
        commands::library_title,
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
        dev::dev_run_site_test,
        dev::dev_record,
        dev::dev_doctor,
        token_capture::login_sources,
        token_capture::open_login,
        token_capture::token_found
    ]);
    // Мост доступен всем адаптерам через bridge::global() (registry не меняется).
    #[cfg(feature = "devtools")]
    let builder = builder.setup(|app| {
        mangadl_core::bridge::set_global(std::sync::Arc::new(headless_bridge::WebviewBridge::new(
            app.handle().clone(),
        )));
        Ok(())
    });
    #[cfg(not(feature = "devtools"))]
    let builder = builder.invoke_handler(tauri::generate_handler![
        app_bootstrap,
        commands::search_all,
        commands::enrich_title,
        commands::get_chapters,
        commands::download_chapters,
        commands::cancel_download,
        commands::list_tokens,
        commands::save_token,
        commands::clear_token,
        commands::default_output_dir,
        commands::pick_output_dir,
        commands::library_list,
        commands::library_title,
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
        commands::top_refresh
    ]);
    builder
        .run(tauri::generate_context!())
        .expect("Tauri-приложение запускается");
}
