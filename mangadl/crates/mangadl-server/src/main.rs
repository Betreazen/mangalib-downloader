//! CLI сервера: `serve` (HTTP), `admin` (прямо над БД, без сети), `backup`.
use clap::{Parser, Subcommand};
use mangadl_server::{admin, config, db::Db, modules::modules};

#[derive(Parser)]
#[command(name = "mangadl-server", about = "Сервер аккаунтов MangaDL v3")]
struct Cli {
    #[command(subcommand)]
    cmd: Cmd,
}

#[derive(Subcommand)]
enum Cmd {
    /// Запустить HTTP-сервер (конфиг из ENV).
    Serve,
    /// Админ-команды прямо над БД (`MANGADL_DB`).
    Admin {
        #[command(subcommand)]
        cmd: AdminCmd,
    },
}

#[derive(Subcommand)]
enum AdminCmd {
    /// Допустить email ко входу.
    Allow { email: String },
    /// Убрать email из допуска.
    Deny { email: String },
    /// Новая сессия без Google (только при MANGADL_DEV=1); печатает токен.
    DevSession {
        email: String,
        #[arg(long, default_value = "dev")]
        device: String,
    },
    /// Сгенерировать MANGADL_TOKEN_KEY (32 байта, base64).
    GenKey,
}

#[tokio::main]
async fn main() {
    tracing_subscriber::fmt()
        .with_env_filter(
            tracing_subscriber::EnvFilter::try_from_default_env().unwrap_or_else(|_| "info".into()),
        )
        .with_writer(std::io::stderr)
        .init();
    let code = match Cli::parse().cmd {
        Cmd::Serve => serve().await,
        Cmd::Admin { cmd } => run_admin(cmd),
    };
    std::process::exit(code);
}

fn open_db() -> Result<Db, String> {
    let db = Db::open(config::db_path().as_ref()).map_err(|e| format!("открыть БД: {e}"))?;
    mangadl_server::db::migrate(&mut db.lock(), &modules())
        .map_err(|e| format!("миграции: {e}"))?;
    Ok(db)
}

fn run_admin(cmd: AdminCmd) -> i32 {
    if let AdminCmd::GenKey = cmd {
        println!("{}", gen_key());
        return 0;
    }
    if matches!(cmd, AdminCmd::DevSession { .. })
        && std::env::var("MANGADL_DEV").as_deref() != Ok("1")
    {
        eprintln!("команда для разработки: задайте MANGADL_DEV=1");
        return 2;
    }
    let db = match open_db() {
        Ok(db) => db,
        Err(e) => {
            eprintln!("{e}");
            return 1;
        }
    };
    let conn = db.lock();
    let now = chrono::Utc::now().timestamp_millis();
    let res = match cmd {
        AdminCmd::Allow { email } => {
            admin::allow(&conn, &email).map(|_| format!("допущен: {email}"))
        }
        AdminCmd::Deny { email } => admin::deny(&conn, &email).map(|_| format!("убран: {email}")),
        // Только токен, одной строкой: его забирают в переменную ($a = ...).
        AdminCmd::DevSession { email, device } => {
            admin::dev_session(&conn, &email, &device, now).map(|s| s.token)
        }
        AdminCmd::GenKey => unreachable!("обработано выше"),
    };
    match res {
        Ok(out) => {
            println!("{out}");
            0
        }
        Err(e) => {
            eprintln!("{e}");
            1
        }
    }
}

fn gen_key() -> String {
    use base64::Engine;
    base64::engine::general_purpose::STANDARD.encode(rand::random::<[u8; 32]>())
}

async fn serve() -> i32 {
    let config = match config::Config::from_env() {
        Ok(c) => c,
        Err(e) => {
            eprintln!("{e}");
            return 2;
        }
    };
    let db = match open_db() {
        Ok(db) => db,
        Err(e) => {
            eprintln!("{e}");
            return 1;
        }
    };
    let google = mangadl_server::auth::google::GoogleVerifier::google(&config.google_client_ids);
    let mods = modules();
    let state = match mangadl_server::build_state(config.clone(), db, google, &mods) {
        Ok(s) => s,
        Err(e) => {
            eprintln!("миграции: {e}");
            return 1;
        }
    };
    for start in mods.iter().filter_map(|m| m.start) {
        start(state.clone());
    }
    let app = mangadl_server::build_app(state, &mods);
    let listener = match tokio::net::TcpListener::bind(&config.bind).await {
        Ok(l) => l,
        Err(e) => {
            eprintln!("не удалось занять {}: {e}", config.bind);
            return 1;
        }
    };
    tracing::info!(bind = %config.bind, "сервер запущен");
    let served = axum::serve(
        listener,
        app.into_make_service_with_connect_info::<std::net::SocketAddr>(),
    )
    .with_graceful_shutdown(async {
        let _ = tokio::signal::ctrl_c().await;
    })
    .await;
    match served {
        Ok(()) => 0,
        Err(e) => {
            eprintln!("сервер остановился: {e}");
            1
        }
    }
}
