//! CLI сервера (спека §12): `serve` (HTTP), `admin` (прямо над БД, без сети),
//! `backup`. `admin tracker` — здоровье трекера S3.
use std::path::PathBuf;

use clap::{Parser, Subcommand};
use mangadl_server::{admin, config, crypto::TokenCipher, db::Db, modules::modules};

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
    /// Снимок БД: VACUUM INTO <dir>/mangadl-ДАТА.db + ротация.
    Backup {
        dir: PathBuf,
        #[arg(long, default_value_t = 14)]
        keep: usize,
    },
}

#[derive(Subcommand)]
enum AdminCmd {
    /// Допустить email ко входу.
    Allow { email: String },
    /// Убрать email из допуска.
    Deny { email: String },
    /// Пользователи: ник, email, устройства, последний визит.
    Users,
    /// Отозвать устройство (его сессии + хуки модулей).
    Revoke { device_id: String },
    /// Отозвать все устройства пользователя.
    RevokeUser { nick: String },
    /// Удалить пользователя со всеми данными (D21).
    DeleteUser { nick: String },
    /// Мастер-токен сайта берётся у пользователя с этим ником (D32).
    Master {
        source: String,
        #[arg(long)]
        from: String,
    },
    /// Убрать мастер-токен сайта.
    MasterRm { source: String },
    /// Сбои по сайтам из отчётов клиентов.
    Health {
        #[arg(long, default_value_t = 1)]
        days: i64,
    },
    /// Минимальная версия клиента (старше — 426 «обновите приложение»).
    MinClient { version: String },
    /// Новая сессия без Google (только при MANGADL_DEV=1); печатает токен.
    DevSession {
        email: String,
        #[arg(long, default_value = "dev")]
        device: String,
    },
    /// Сгенерировать MANGADL_TOKEN_KEY (32 байта, base64).
    GenKey,
    /// Здоровье серверного трекера: сайты, цели, сбои (S3, D33).
    Tracker,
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
        Cmd::Admin { cmd } => report(run_admin(cmd)),
        Cmd::Backup { dir, keep } => report(open_db().and_then(|db| {
            let path = admin::backup(&db.lock(), &dir, keep, chrono::Utc::now())?;
            Ok(format!("бэкап: {}", path.display()))
        })),
    };
    std::process::exit(code);
}

/// Ошибка → stderr и код 1; DevSession без MANGADL_DEV — код 2 (см. run_admin).
fn report(res: Result<String, String>) -> i32 {
    match res {
        Ok(out) => {
            println!("{out}");
            0
        }
        Err(e) if e.starts_with("команда для разработки") => {
            eprintln!("{e}");
            2
        }
        Err(e) => {
            eprintln!("{e}");
            1
        }
    }
}

fn open_db() -> Result<Db, String> {
    let db = Db::open(config::db_path().as_ref()).map_err(|e| format!("открыть БД: {e}"))?;
    mangadl_server::db::migrate(&mut db.lock(), &modules())
        .map_err(|e| format!("миграции: {e}"))?;
    Ok(db)
}

/// Ключ для хуков отзыва: из ENV, иначе нулевой (хуки site_token не пишут).
fn cli_cipher() -> TokenCipher {
    let key = std::env::var("MANGADL_TOKEN_KEY")
        .ok()
        .and_then(|k| config::decode_key(&k))
        .unwrap_or([0; 32]);
    TokenCipher::new(key)
}

fn fmt_time(ms: Option<i64>) -> String {
    ms.and_then(chrono::DateTime::from_timestamp_millis)
        .map(|t| t.format("%Y-%m-%d %H:%M").to_string())
        .unwrap_or_else(|| "—".into())
}

fn run_admin(cmd: AdminCmd) -> Result<String, String> {
    match &cmd {
        AdminCmd::GenKey => return Ok(admin::gen_key()),
        AdminCmd::DevSession { .. } if std::env::var("MANGADL_DEV").as_deref() != Ok("1") => {
            return Err("команда для разработки: задайте MANGADL_DEV=1".into())
        }
        _ => {}
    }
    let db = open_db()?;
    let mut conn = db.lock();
    let now = chrono::Utc::now().timestamp_millis();
    let e = |e: rusqlite::Error| e.to_string();
    match cmd {
        AdminCmd::Allow { email } => admin::allow(&conn, &email)
            .map(|_| format!("допущен: {email}"))
            .map_err(e),
        AdminCmd::Deny { email } => admin::deny(&conn, &email)
            .map(|_| format!("убран: {email}"))
            .map_err(e),
        AdminCmd::Users => {
            let rows = admin::users(&conn).map_err(e)?;
            let mut out = String::from("ник | email | устройств | последний визит");
            for u in rows {
                out.push_str(&format!(
                    "\n{} | {} | {} | {}",
                    u.nick.as_deref().unwrap_or("—"),
                    u.email,
                    u.devices,
                    fmt_time(u.last_seen)
                ));
            }
            Ok(out)
        }
        AdminCmd::Revoke { device_id } => admin::revoke(&mut conn, &cli_cipher(), &device_id, now)
            .map(|_| format!("устройство {device_id} отозвано")),
        AdminCmd::RevokeUser { nick } => admin::revoke_user(&mut conn, &cli_cipher(), &nick, now)
            .map(|n| format!("отозвано устройств: {n}")),
        AdminCmd::DeleteUser { nick } => {
            admin::delete_user(&conn, &nick).map(|_| format!("пользователь {nick} удалён"))
        }
        AdminCmd::Master { source, from } => {
            admin::master_set(&conn, &source, &from).map(|_| format!("мастер {source} ← {from}"))
        }
        AdminCmd::MasterRm { source } => admin::master_rm(&conn, &source)
            .map(|_| format!("мастер {source} убран"))
            .map_err(e),
        AdminCmd::Health { days } => {
            let rows = admin::health(&conn, days, now).map_err(e)?;
            let mut out = format!("сбои за {days} дн.: сайт | шаг | вид | сколько");
            for (src, step, kind, n) in rows {
                let src = if src.is_empty() { "—".into() } else { src };
                out.push_str(&format!("\n{src} | {step} | {kind} | {n}"));
            }
            Ok(out)
        }
        AdminCmd::MinClient { version } => admin::set_min_client(&conn, &version)
            .map(|_| format!("минимальная версия клиента: {version}"))
            .map_err(e),
        // Только токен, одной строкой: его забирают в переменную ($a = ...).
        AdminCmd::DevSession { email, device } => admin::dev_session(&conn, &email, &device, now)
            .map(|s| s.token)
            .map_err(e),
        AdminCmd::Tracker => mangadl_server::tracker::admin_report(&conn).map_err(e),
        AdminCmd::GenKey => unreachable!("обработано выше"),
    }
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
