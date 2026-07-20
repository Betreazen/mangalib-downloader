//! Per-site live-смоук (TESTING §3): полный pipeline каждого verified-источника
//! на живой сети. Гоняется ТОЛЬКО при `MANGADL_LIVE=1` — иначе skip, чтобы флап
//! сайтов не красил обычный `cargo test` и PR-гейт.

use mangadl_core::{devtools, registry, SourceStatus};

#[tokio::test]
async fn live_smoke_verified_sources() {
    if std::env::var("MANGADL_LIVE").as_deref() != Ok("1") {
        eprintln!("skip: живой смоук включается MANGADL_LIVE=1");
        return;
    }
    let mut failed: Vec<String> = Vec::new();
    for m in registry::source_meta() {
        if m.status != SourceStatus::Verified {
            continue;
        }
        let report =
            devtools::run_site_test(m.id, "берсерк", None, devtools::TestOpts::default()).await;
        let marks: Vec<String> = report
            .steps
            .iter()
            .map(|s| format!("{}{}", s.name, if s.ok { "✓" } else { "✗" }))
            .collect();
        eprintln!("{:<12} {}", m.id, marks.join(" "));
        if !report.is_ok() {
            failed.push(format!(
                "{}: {}",
                m.id,
                report.error.as_deref().unwrap_or("шаг не ок")
            ));
        }
    }
    assert!(failed.is_empty(), "живой смоук упал: {failed:#?}");
}
