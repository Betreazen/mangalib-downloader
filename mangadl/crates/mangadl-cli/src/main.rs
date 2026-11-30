//! mangadl-cli — консольный интерфейс ядра: `sources`/`search` (пользовательские)
//! и QA-инструменты `test-source`/`test-all`/`record`/`doctor`. Скачка глав —
//! в GUI (service доступен и отсюда при необходимости).

use mangadl_core::registry;
use mangadl_core::{devtools, record, tokens, AggregatedTitle, Aggregator, SourceStatus};

/// Логи для дебага. По умолчанию тихо (`warn`); `RUST_LOG=debug` (или
/// `RUST_LOG=mangadl_core=debug`) включает подробности. Пишем в stderr —
/// stdout остаётся чистым (машиночитаемый вывод команд).
fn init_tracing() {
    use tracing_subscriber::{fmt, EnvFilter};
    let filter = EnvFilter::try_from_default_env().unwrap_or_else(|_| EnvFilter::new("warn"));
    fmt()
        .with_env_filter(filter)
        .with_writer(std::io::stderr)
        .with_target(false)
        .init();
}

fn print_errors(errors: &[(String, String)]) {
    for (sid, msg) in errors {
        let short: String = msg.chars().take(100).collect();
        eprintln!("  · {sid}: {short}");
    }
}

fn cmd_sources() {
    println!("{:<12} {:<10} {:<3} НАЗВАНИЕ", "ID", "СТАТУС", "DL");
    for m in registry::source_meta() {
        println!(
            "{:<12} {:<10} {:<3} {}",
            m.id,
            m.status.as_str(),
            if m.can_download { "да" } else { "—" },
            m.name
        );
        if !m.notes.is_empty() {
            println!("{:<12} └ {}", "", m.notes);
        }
    }
}

async fn resolve_best(
    agg: &Aggregator,
    query: &str,
    source_ids: Option<&[String]>,
) -> Option<AggregatedTitle> {
    println!("🔎 Ищу «{query}» по всем сайтам…");
    let (mut titles, errors) = agg.search_all(query, source_ids, 5).await;
    print_errors(&errors);
    if titles.is_empty() {
        println!("Ничего не найдено.");
        return None;
    }
    titles.sort_by_key(|t| std::cmp::Reverse(t.matches.len()));
    let mut top = titles.into_iter().next().expect("titles не пуст");
    println!(
        "📚 «{}» найдена на {} сайт(ах). Уточняю число глав…",
        top.key_title,
        top.matches.len()
    );
    let errors = agg.enrich_counts(&mut top).await;
    print_errors(&errors);
    Some(top)
}

async fn cmd_search(query: &str, source_ids: Option<&[String]>) {
    let agg = Aggregator::new(None);
    let Some(top) = resolve_best(&agg, query, source_ids).await else {
        return;
    };
    let Some(best) = top.best() else {
        return; // resolve_best не отдаёт пустую группу, но не паникуем
    };
    let best_ptr = best as *const _;
    for m in top.sorted_matches() {
        let mark = if std::ptr::eq(m, best_ptr) {
            "⭐"
        } else {
            "  "
        };
        let count = m
            .chapters_count
            .map(|c| c.to_string())
            .unwrap_or_else(|| "None".into());
        println!(
            "{mark} {:<11} {:>4} гл.  {}",
            m.source_id(),
            count,
            m.result.url
        );
    }
    println!(
        "\n➡  Актуальнее всего: {} — {} глав.",
        best.source_id(),
        best.chapters_count.unwrap_or(0)
    );
}

/// Полный pipeline одного сайта, отчёт JSON'ом, exit-код.
async fn cmd_test_source(source_id: &str, query: &str) -> i32 {
    let token = tokens::load_tokens().get(source_id).cloned();
    let report =
        devtools::run_site_test(source_id, query, token, devtools::TestOpts::default()).await;
    println!(
        "{}",
        serde_json::to_string_pretty(&report).expect("отчёт сериализуется")
    );
    i32::from(!report.is_ok())
}

/// Pipeline по всем источникам, сводка + exit-код.
/// stub -> skip; падение unverified -> warn; exit ≠ 0 только по verified.
async fn cmd_test_all(query: &str, verified_only: bool) -> i32 {
    let all_tokens = tokens::load_tokens();
    let mut verified_failed = false;
    println!("{:<12} {:<10} {:>5}  ИТОГ", "ID", "СТАТУС", "ШАГИ");
    for m in registry::source_meta() {
        if m.status == SourceStatus::Stub || (verified_only && m.status != SourceStatus::Verified) {
            continue;
        }
        let token = all_tokens.get(m.id).cloned();
        let report =
            devtools::run_site_test(m.id, query, token, devtools::TestOpts::default()).await;
        let steps: Vec<String> = report
            .steps
            .iter()
            .map(|s| format!("{}{}", s.name, if s.ok { "✓" } else { "✗" }))
            .collect();
        let outcome = if report.is_ok() {
            "ok".to_string()
        } else {
            let err = report.error.as_deref().unwrap_or("не ок");
            let short: String = err.chars().take(80).collect();
            if m.status == SourceStatus::Verified {
                verified_failed = true;
                format!("FAIL: {short}")
            } else {
                format!("warn: {short}")
            }
        };
        println!(
            "{:<12} {:<10} {:>5}  {outcome}",
            m.id,
            m.status.as_str(),
            steps.len()
        );
        if !steps.is_empty() {
            println!("{:<12} └ {}", "", steps.join(" "));
        }
    }
    i32::from(verified_failed)
}

/// Записать сырые ответы pipeline в фикстуры.
async fn cmd_record(source_id: &str, query: &str) -> i32 {
    let token = tokens::load_tokens().get(source_id).cloned();
    let dir = record::default_fixtures_dir();
    let (report, saved) = devtools::record_site(source_id, query, token, &dir).await;
    match saved {
        Ok(paths) if paths.is_empty() => {
            eprintln!("Ответов не записано (источник не ходил через get_text?)");
        }
        Ok(paths) => {
            println!("Записано файлов: {}", paths.len());
            for p in paths {
                println!("  {}", p.display());
            }
        }
        Err(e) => {
            eprintln!("Ошибка записи фикстур: {e}");
            return 1;
        }
    }
    i32::from(!report.is_ok())
}

/// Health-чек всех источников лёгким поиском.
/// stub -> skip, unverified -> warn; exit ≠ 0, если упал verified.
/// Проверка входов: значения токенов не печатаем — только состояние.
async fn cmd_login_check(path: Option<&std::path::Path>) {
    let toks = path.map_or_else(tokens::load_tokens, tokens::load_tokens_from);
    // Сервер ротирует сессию (ReadManga: remember-me) — обновлённый jar пишем
    // обратно в тот же файл, иначе проверка сожгла бы вход.
    let file = path.map(std::path::Path::to_path_buf);
    mangadl_core::session_jar::set_rotation_sink(move |id, prev, next| {
        let stored = file
            .as_deref()
            .map_or_else(tokens::load_tokens, tokens::load_tokens_from);
        if stored.get(id).map(|t| t.trim()) != Some(prev.trim()) {
            return;
        }
        let saved = match &file {
            Some(p) => tokens::save_token_to(p, id, next),
            None => tokens::save_token(id, next),
        };
        match saved {
            Ok(()) => eprintln!("{id}: сервер обновил куки сессии — сохранено"),
            Err(e) => eprintln!("{id}: не сохранить обновлённые куки: {e}"),
        }
    });
    for m in registry::source_meta() {
        let st = mangadl_core::login::check_login(m.id, toks.get(m.id).map(String::as_str)).await;
        println!("{:<12} {st:?}", m.id);
    }
}

async fn cmd_doctor() -> i32 {
    let rows = devtools::run_doctor(&tokens::load_tokens(), "naruto").await;
    println!("{:<12} {:<10} {:>6}  РЕЗУЛЬТАТ", "ID", "СТАТУС", "МС");
    let mut verified_failed = false;
    for r in &rows {
        verified_failed |= r.verified_failure;
        if r.skipped {
            println!(
                "{:<12} {:<10} {:>6}  {}",
                r.id,
                r.status.as_str(),
                "—",
                r.message
            );
        } else if r.ok {
            println!(
                "{:<12} {:<10} {:>6}  {}",
                r.id,
                r.status.as_str(),
                r.ms,
                r.message
            );
        } else {
            let mark = if r.verified_failure { "FAIL" } else { "warn" };
            println!(
                "{:<12} {:<10} {:>6}  {mark}: {}",
                r.id,
                r.status.as_str(),
                r.ms,
                r.message
            );
        }
    }
    i32::from(verified_failed)
}

/// Симулятор сходимости против живого сервера (docs/v3/S1-SIM.md): два
/// аккаунта во временной папке, случайные правки, офлайн, финальное сравнение.
async fn cmd_sim(server: &str, sa: &str, sb: &str, seed: u64, steps: usize) -> i32 {
    use mangadl_account::{client::SyncClient, sim, Account};
    let tmp = std::env::temp_dir().join(format!("mangadl-sim-{seed}-{}", std::process::id()));
    let open = |name: &str| Account::open(&tmp.join(name), &format!("sim-{name}"));
    let (a, b) = match (open("a"), open("b")) {
        (Ok(a), Ok(b)) => (a, b),
        (Err(e), _) | (_, Err(e)) => {
            eprintln!("sim: аккаунт во {}: {e}", tmp.display());
            return 1;
        }
    };
    let ver = env!("CARGO_PKG_VERSION");
    let (ca, cb) = (
        SyncClient::new(server, sa, ver),
        SyncClient::new(server, sb, ver),
    );
    let cfg = sim::SimConfig {
        seed,
        steps,
        titles: 6,
    };
    match sim::run(&a, &ca, &b, &cb, &cfg).await {
        Ok(r) => {
            println!(
                "сошлось: правок {}, синков {}, записей {} (папка {})",
                r.edits,
                r.syncs,
                r.records,
                tmp.display()
            );
            0
        }
        Err(e) => {
            eprintln!("НЕ сошлось: {e}");
            1
        }
    }
}

#[tokio::main]
async fn main() {
    init_tracing();
    let args: Vec<String> = std::env::args().skip(1).collect();
    match args.first().map(String::as_str) {
        Some("sources") => cmd_sources(),
        Some("search") if args.len() >= 2 => {
            // --sources id1,id2 — ограничить сверку конкретными сайтами.
            let ids: Option<Vec<String>> = args
                .iter()
                .position(|a| a == "--sources")
                .and_then(|i| args.get(i + 1))
                .map(|v| v.split(',').map(str::to_string).collect());
            cmd_search(&args[1], ids.as_deref()).await;
        }
        Some("test-source") if args.len() >= 3 => {
            std::process::exit(cmd_test_source(&args[1], &args[2]).await);
        }
        Some("test-all") => {
            let verified_only = args.iter().any(|a| a == "--verified-only");
            let query = args
                .iter()
                .skip(1)
                .find(|a| !a.starts_with("--"))
                .map(String::as_str)
                .unwrap_or("берсерк");
            std::process::exit(cmd_test_all(query, verified_only).await);
        }
        Some("record") if args.len() >= 3 => {
            std::process::exit(cmd_record(&args[1], &args[2]).await);
        }
        Some("doctor") => std::process::exit(cmd_doctor().await),
        // login-check [--tokens <путь к tokens.json>]: состояние входа по сайтам (D65).
        Some("login-check") => {
            let path = args
                .iter()
                .position(|a| a == "--tokens")
                .and_then(|i| args.get(i + 1));
            cmd_login_check(path.map(std::path::Path::new)).await;
        }
        Some("sim") => {
            let opt = |name: &str| {
                args.iter()
                    .position(|a| a == name)
                    .and_then(|i| args.get(i + 1))
                    .cloned()
            };
            let (Some(server), Some(sa), Some(sb)) =
                (opt("--server"), opt("--session-a"), opt("--session-b"))
            else {
                eprintln!("sim: нужны --server, --session-a, --session-b (docs/v3/S1-SIM.md)");
                std::process::exit(2);
            };
            let seed = opt("--seed").and_then(|v| v.parse().ok()).unwrap_or(42);
            let steps = opt("--steps").and_then(|v| v.parse().ok()).unwrap_or(300);
            std::process::exit(cmd_sim(&server, &sa, &sb, seed, steps).await);
        }
        _ => {
            eprintln!(
                "usage: mangadl-cli sources | search <query> [--sources id1,id2] \
                 | test-source <id> <query> | test-all [query] [--verified-only] \
                 | record <id> <query> | doctor \
                 | sim --server <url> --session-a <t> --session-b <t> [--seed N] [--steps N]"
            );
            std::process::exit(2);
        }
    }
}
