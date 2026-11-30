//! device-sim — второе устройство пользователя без GUI (S4 §11.3).
//!
//! ```text
//! device-sim --server <url> --name <имя> --library <папка> [--session <токен>] <команда> [арг…]
//!   --library — папка вывода устройства (тайтлы — в её Library/, как у приложения)
//!   login-dev [--email e]          сессия через `mangadl-server admin dev-session`
//!                                  (env MANGADL_DB сервера; бинарь — MANGADL_SERVER_BIN
//!                                  или mangadl-server.exe рядом) → {"session","device_id"}
//!   push-inventory                 опубликовать главы из --library → {"published","titles"}
//!   send <device> <uid> <выбор> [--source id --manga id --title t]
//!                                  выбор: all | from:<N> | keys:<k1,k2> → {"id"}
//!   status                         {"device_id","devices","sent","pending","inventory"}
//!   serve [--exec fake|real] [--interval 2] [--fail-rate 0.2]
//!                                  синк каждые N с, принимать команды, «качать»,
//!                                  слать статусы; события — JSON по строке в stdout
//! ```
//! Разовые команды печатают ОДИН JSON и выходят с 0; ошибка — код 1, текст в stderr.
use std::path::{Path, PathBuf};
use std::time::Duration;

use mangadl_account::client::SyncClient;
use mangadl_account::devices::{self, Out};
use mangadl_account::Account;
use mangadl_core::remote::{select_chapters, CommandState, CommandStatus, RemoteCommand, Select};
use mangadl_core::{registry, service, FsStorage, Library};
use mangadl_sync::Kind;
use serde_json::{json, Value};

const VERSION: &str = env!("CARGO_PKG_VERSION");

struct Opts {
    server: String,
    name: String,
    library: PathBuf,
    session: Option<String>,
    cmd: String,
    args: Vec<String>,
}

/// `--ключ значение` из списка; остальное — позиционные.
fn flag(args: &[String], key: &str) -> Option<String> {
    args.iter()
        .position(|a| a == key)
        .and_then(|i| args.get(i + 1))
        .cloned()
}

fn positional(args: &[String]) -> Vec<String> {
    let mut out = Vec::new();
    let mut skip = false;
    for a in args {
        if skip {
            skip = false;
        } else if a.starts_with("--") {
            skip = true;
        } else {
            out.push(a.clone());
        }
    }
    out
}

fn parse_opts() -> Result<Opts, String> {
    let all: Vec<String> = std::env::args().skip(1).collect();
    let pos = positional(&all);
    let cmd = pos
        .first()
        .cloned()
        .ok_or("нет команды (login-dev|push-inventory|send|status|serve)")?;
    let need = |k: &str| flag(&all, k).ok_or(format!("нужен {k}"));
    Ok(Opts {
        server: need("--server")?,
        name: flag(&all, "--name").unwrap_or_else(|| "Телефон (сим)".into()),
        library: PathBuf::from(need("--library")?),
        session: flag(&all, "--session"),
        args: all
            .iter()
            .skip_while(|a| **a != cmd)
            .skip(1)
            .cloned()
            .collect(),
        cmd,
    })
}

/// Своё состояние симулятора — рядом с «диском» устройства.
fn state_dir(lib: &Path) -> PathBuf {
    lib.join(".device-sim")
}

fn saved_session(lib: &Path) -> Option<String> {
    std::fs::read_to_string(state_dir(lib).join("session"))
        .ok()
        .map(|s| s.trim().to_string())
}

fn server_bin() -> PathBuf {
    std::env::var_os("MANGADL_SERVER_BIN")
        .map(PathBuf::from)
        .unwrap_or_else(|| {
            std::env::current_exe()
                .ok()
                .and_then(|e| e.parent().map(|d| d.join("mangadl-server.exe")))
                .unwrap_or_else(|| PathBuf::from("mangadl-server"))
        })
}

fn admin(args: &[&str]) -> Result<String, String> {
    let out = std::process::Command::new(server_bin())
        .arg("admin")
        .args(args)
        .env("MANGADL_DEV", "1")
        .output()
        .map_err(|e| format!("mangadl-server не запустился: {e}"))?;
    if !out.status.success() {
        return Err(String::from_utf8_lossy(&out.stderr).trim().to_string());
    }
    Ok(String::from_utf8_lossy(&out.stdout).trim().to_string())
}

struct Device {
    client: SyncClient,
    account: Account,
    lib: Library,
}

/// Клиент + БД аккаунта этого устройства (id — у сервера, по `current`).
async fn open(o: &Opts) -> Result<Device, String> {
    let session = o
        .session
        .clone()
        .or_else(|| saved_session(&o.library))
        .ok_or("нет сессии: --session или сначала login-dev")?;
    let client = SyncClient::new(&o.server, &session, VERSION);
    let me = client
        .devices()
        .await
        .map_err(|e| e.to_string())?
        .into_iter()
        .find(|d| d.current)
        .ok_or("сервер не вернул текущее устройство")?;
    let account =
        Account::open(&state_dir(&o.library).join(&me.id), &me.id).map_err(|e| e.to_string())?;
    Ok(Device {
        client,
        account,
        lib: Library::new(&o.library),
    })
}

async fn sync(d: &Device) -> Result<(), String> {
    d.client
        .sync(&d.account)
        .await
        .map(|_| ())
        .map_err(|e| e.to_string())
}

fn parse_select(s: &str) -> Result<Select, String> {
    if s == "all" {
        return Ok(Select::All);
    }
    if let Some(n) = s.strip_prefix("from:") {
        return Ok(Select::From { chapter: n.into() });
    }
    if let Some(k) = s.strip_prefix("keys:") {
        return Ok(Select::Keys {
            keys: k.split(',').map(String::from).collect(),
        });
    }
    Err(format!("выбор глав «{s}»: all | from:<N> | keys:<k1,k2>"))
}

async fn login_dev(o: &Opts) -> Result<Value, String> {
    let email = flag(&o.args, "--email").unwrap_or_else(|| "sim@e2e.local".into());
    admin(&["allow", &email])?;
    let session = admin(&["dev-session", &email, "--device", &o.name])?;
    std::fs::create_dir_all(state_dir(&o.library)).map_err(|e| e.to_string())?;
    std::fs::write(state_dir(&o.library).join("session"), &session).map_err(|e| e.to_string())?;
    let opts = Opts {
        session: Some(session.clone()),
        ..clone_opts(o)
    };
    let d = open(&opts).await?;
    Ok(json!({ "session": session, "device_id": d.account.device_id() }))
}

fn clone_opts(o: &Opts) -> Opts {
    Opts {
        server: o.server.clone(),
        name: o.name.clone(),
        library: o.library.clone(),
        session: o.session.clone(),
        cmd: o.cmd.clone(),
        args: o.args.clone(),
    }
}

async fn push_inventory(o: &Opts) -> Result<Value, String> {
    let d = open(o).await?;
    d.lib.ensure_uids().map_err(|e| e.to_string())?;
    let n = devices::publish(&d.account, &d.lib, None).map_err(|e| e.to_string())?;
    sync(&d).await?;
    let titles = devices::inventory_map(&d.account)
        .map_err(|e| e.to_string())?
        .len();
    Ok(json!({ "published": n, "titles": titles }))
}

async fn send(o: &Opts) -> Result<Value, String> {
    let pos = positional(&o.args);
    let [target, uid, sel] = &pos[..] else {
        return Err("send <device> <uid> <выбор>".into());
    };
    let d = open(o).await?;
    let cmd = RemoteCommand {
        target: target.clone(),
        from: d.account.device_id().into(),
        uid: uid.clone(),
        title: flag(&o.args, "--title").unwrap_or_else(|| "Тайтл (сим)".into()),
        cover_url: String::new(),
        source_id: flag(&o.args, "--source").unwrap_or_else(|| "mock".into()),
        manga_id: flag(&o.args, "--manga").unwrap_or_else(|| "1".into()),
        branch_id: None,
        select: parse_select(sel)?,
        created_at: d.account.now_ms(),
    };
    let id = uuid::Uuid::now_v7().to_string();
    d.account
        .put_local(Kind::Command, "", &id, Some(devices::to_value(&cmd)))
        .map_err(|e| e.to_string())?;
    sync(&d).await?;
    Ok(json!({ "id": id }))
}

async fn status(o: &Opts) -> Result<Value, String> {
    let d = open(o).await?;
    sync(&d).await?;
    let devs = d.client.devices().await.map_err(|e| e.to_string())?;
    let err = |e: mangadl_account::AccountError| e.to_string();
    Ok(json!({
        "device_id": d.account.device_id(),
        "name": o.name,
        "devices": devs,
        "sent": devices::sent(&d.account, None).map_err(err)?,
        "inventory": devices::inventory_map(&d.account).map_err(err)?,
    }))
}

fn emit(v: Value) {
    println!("{v}");
}

/// «Скачать» без сети: папки глав с одной страницей-заглушкой. Без списка
/// глав сайта: `all` = 1–3, `from:N` = N…N+2, `keys` — как есть.
fn fake_download(lib: &Library, c: &RemoteCommand) -> Result<usize, String> {
    lib.ensure_title(&c.title, &c.source_id, &c.manga_id, &c.cover_url, None)
        .map_err(|e| e.to_string())?;
    let dir = lib.title_dir(&c.title);
    let dir_name = dir
        .file_name()
        .map(|n| n.to_string_lossy().into_owned())
        .unwrap_or_default();
    lib.set_uid(&dir_name, &c.uid).map_err(|e| e.to_string())?;
    let chapters: Vec<String> = match &c.select {
        Select::All => (1..=3).map(|n| format!("Глава {n}")).collect(),
        Select::From { chapter } => {
            let n: u32 = chapter.parse().unwrap_or(1);
            (n..n + 3).map(|n| format!("Глава {n}")).collect()
        }
        // Ключ «<том>-<номер>» → имя папки, как у загрузчика (reader.rs разбирает обратно).
        Select::Keys { keys } => keys
            .iter()
            .map(|k| match k.split_once('-') {
                Some(("", num)) => format!("Глава {num}"),
                Some((vol, num)) => format!("Том {vol} Глава {num}"),
                None => format!("Глава {k}"),
            })
            .collect(),
    };
    for ch in &chapters {
        let p = dir.join(ch);
        std::fs::create_dir_all(&p).map_err(|e| e.to_string())?;
        std::fs::write(p.join("001.jpg"), b"sim").map_err(|e| e.to_string())?;
    }
    Ok(chapters.len())
}

/// По-настоящему: свежий список глав сайта, выбор по команде, обычная скачка.
async fn real_download(lib: &Library, c: &RemoteCommand) -> Result<usize, String> {
    let src = registry::create_source(&c.source_id, None).ok_or("неизвестный источник")?;
    let all = src
        .get_chapters(&c.manga_id)
        .await
        .map_err(|e| e.to_string())?;
    let chosen = select_chapters(&all, &c.select, c.branch_id.as_deref());
    let manga = service::MangaRef {
        title: &c.title,
        manga_id: &c.manga_id,
        cover_url: &c.cover_url,
        adult: None,
    };
    let storage = FsStorage::new(lib.root());
    let rep = service::download_chapters(
        src.as_ref(),
        &manga,
        &chosen,
        &storage,
        lib,
        &service::JobOpts::default(),
        None,
        None,
    )
    .await;
    if let Some(dir) = lib.dir_by_uid(&c.uid).or_else(|| Some(c.title.clone())) {
        if lib.read_meta(&dir).is_some_and(|m| m.uid != c.uid) {
            lib.set_uid(&dir, &c.uid).map_err(|e| e.to_string())?;
        }
    }
    Ok(rep.chapters_done)
}

/// Детерминированный «сбой» по id команды (без rand): доля ≈ fail_rate.
fn should_fail(id: &str, rate: f64) -> bool {
    let h = id
        .bytes()
        .fold(0u32, |h, b| h.wrapping_mul(31).wrapping_add(b.into()));
    f64::from(h % 1000) / 1000.0 < rate
}

async fn serve(o: &Opts) -> Result<(), String> {
    let d = open(o).await?;
    let real = flag(&o.args, "--exec").as_deref() == Some("real");
    let every = flag(&o.args, "--interval")
        .and_then(|s| s.parse().ok())
        .unwrap_or(2u64);
    let fail_rate: f64 = flag(&o.args, "--fail-rate")
        .and_then(|s| s.parse().ok())
        .unwrap_or(0.0);
    let known = |id: &str| registry::source_meta().iter().any(|m| m.id == id) || id == "mock";
    emit(json!({ "event": "ready", "device_id": d.account.device_id() }));
    loop {
        match sync(&d).await {
            Ok(()) => emit(json!({ "event": "sync", "ok": true })),
            Err(e) => emit(json!({ "event": "sync", "ok": false, "error": e })),
        }
        let outs = devices::process(&d.account, &known).map_err(|e| e.to_string())?;
        for out in outs {
            let Out::Queue(inc) = out else { continue };
            emit(json!({ "event": "command", "id": inc.id, "state": "accepted" }));
            let res = if should_fail(&inc.id, fail_rate) {
                Err("сбой симулятора (--fail-rate)".to_string())
            } else if real {
                real_download(&d.lib, &inc.command).await
            } else {
                fake_download(&d.lib, &inc.command)
            };
            let st = match &res {
                Ok(n) => CommandStatus {
                    state: CommandState::Done,
                    done: Some(*n),
                    failed: None,
                    locked: None,
                    error: None,
                    at: d.account.now_ms(),
                },
                Err(e) => CommandStatus {
                    state: CommandState::Failed,
                    done: None,
                    failed: None,
                    locked: None,
                    error: Some(e.clone()),
                    at: d.account.now_ms(),
                },
            };
            d.account
                .put_local(
                    Kind::CommandState,
                    "",
                    &inc.id,
                    Some(devices::to_value(&st)),
                )
                .map_err(|e| e.to_string())?;
            let _ = devices::publish(&d.account, &d.lib, None);
            emit(
                json!({ "event": "command", "id": inc.id, "state": st.state, "done": st.done, "error": st.error }),
            );
        }
        for s in devices::finished_unseen(&d.account).map_err(|e| e.to_string())? {
            emit(json!({ "event": "sent_done", "id": s.id, "status": s.status }));
        }
        tokio::time::sleep(Duration::from_secs(every)).await;
    }
}

#[tokio::main]
async fn main() {
    let res = async {
        let o = parse_opts()?;
        match o.cmd.as_str() {
            "login-dev" => login_dev(&o).await.map(Some),
            "push-inventory" => push_inventory(&o).await.map(Some),
            "send" => send(&o).await.map(Some),
            "status" => status(&o).await.map(Some),
            "serve" => serve(&o).await.map(|_| None),
            other => Err(format!("неизвестная команда {other}")),
        }
    }
    .await;
    match res {
        Ok(Some(v)) => println!("{v}"),
        Ok(None) => {}
        Err(e) => {
            eprintln!("device-sim: {e}");
            std::process::exit(1);
        }
    }
}
