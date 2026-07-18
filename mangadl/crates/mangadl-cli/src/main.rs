//! mangadl-cli — порт `mangalib_dl/sources/cli.py` (Фаза 2: sources + search;
//! Фаза 3: test-source + doctor; download и test-all/record — Фазы 4–5).
//! Формат вывода повторяет Python-CLI — так сверяется паритет DoD-1.

use std::time::Instant;

use mangadl_core::registry;
use mangadl_core::{devtools, tokens, AggregatedTitle, Aggregator, SourceStatus};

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
    let best_ptr = top.best() as *const _;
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
    let best = top.best();
    println!(
        "\n➡  Актуальнее всего: {} — {} глав.",
        best.source_id(),
        best.chapters_count.unwrap_or(0)
    );
}

/// Полный pipeline одного сайта, отчёт JSON'ом, exit-код (TESTING §3, DoD-2).
async fn cmd_test_source(source_id: &str, query: &str) -> i32 {
    let token = tokens::load_tokens().get(source_id).cloned();
    let report = devtools::run_site_test(source_id, query, token).await;
    println!(
        "{}",
        serde_json::to_string_pretty(&report).expect("отчёт сериализуется")
    );
    i32::from(!report.is_ok())
}

/// Health-чек всех источников лёгким поиском (TESTING §2).
/// stub -> skip, unverified -> warn; exit ≠ 0, если упал verified.
async fn cmd_doctor() -> i32 {
    let all_tokens = tokens::load_tokens();
    let mut verified_failed = false;
    println!("{:<12} {:<10} {:>6}  РЕЗУЛЬТАТ", "ID", "СТАТУС", "МС");
    for m in registry::source_meta() {
        if m.status == SourceStatus::Stub {
            println!("{:<12} {:<10} {:>6}  skip (заглушка)", m.id, "stub", "—");
            continue;
        }
        let src = registry::create_source(m.id, all_tokens.get(m.id).cloned())
            .expect("id из реестра создаётся");
        let started = Instant::now();
        let outcome = match src.search("naruto", 1).await {
            Ok(r) if !r.is_empty() => Ok(format!("ok ({} тайтл)", r.len())),
            Ok(_) => Err("пустой ответ поиска".to_string()),
            Err(e) => Err(e.to_string()),
        };
        let ms = started.elapsed().as_millis();
        match outcome {
            Ok(msg) => println!("{:<12} {:<10} {:>6}  {msg}", m.id, m.status.as_str(), ms),
            Err(msg) => {
                let short: String = msg.chars().take(100).collect();
                let mark = if m.status == SourceStatus::Verified {
                    verified_failed = true;
                    "FAIL"
                } else {
                    "warn"
                };
                println!(
                    "{:<12} {:<10} {:>6}  {mark}: {short}",
                    m.id,
                    m.status.as_str(),
                    ms
                );
            }
        }
    }
    i32::from(verified_failed)
}

#[tokio::main]
async fn main() {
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
        Some("doctor") => std::process::exit(cmd_doctor().await),
        _ => {
            eprintln!(
                "usage: mangadl-cli sources | search <query> [--sources id1,id2] \
                 | test-source <id> <query> | doctor"
            );
            std::process::exit(2);
        }
    }
}
