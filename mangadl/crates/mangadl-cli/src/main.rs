//! mangadl-cli — порт `mangalib_dl/sources/cli.py` (Фаза 2: sources + search;
//! download и test-source/test-all/record/doctor — Фазы 3 и 5).
//! Формат вывода повторяет Python-CLI — так сверяется паритет DoD-1.

use mangadl_core::registry;
use mangadl_core::{AggregatedTitle, Aggregator};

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
        _ => {
            eprintln!("usage: mangadl-cli sources | search <query> [--sources id1,id2]");
            std::process::exit(2);
        }
    }
}
