//! Dev-инструменты тестирования источников (TESTING §1–3, срез Фазы 3):
//! headless-прогон полного pipeline одного сайта —
//! search → get_chapters → get_pages → скачка первой страницы.
//! CLI-команда `test-source` печатает отчёт; QA-панель Фазы 5 переиспользует
//! те же SiteTestReport/run_site_test через IPC.

use std::time::Instant;

use serde::Serialize;

use crate::convert;
use crate::error::SourceError;
use crate::http;
use crate::registry;
use crate::source::PageInfo;

/// Итог одного шага pipeline.
#[derive(Debug, Serialize)]
pub struct StepResult {
    pub name: &'static str,
    pub ms: u128,
    pub ok: bool,
    pub detail: String,
}

/// Отчёт per-site прогона (TESTING §1; поля превью добавит Фаза 5).
#[derive(Debug, Serialize)]
pub struct SiteTestReport {
    pub source_id: String,
    pub steps: Vec<StepResult>,
    pub titles_found: usize,
    pub chapters_found: usize,
    pub pages_found: usize,
    pub sample_page_urls: Vec<String>,
    pub detected_format: Option<String>,
    pub branches: Vec<String>,
    pub error: Option<String>,
}

impl SiteTestReport {
    fn new(source_id: &str) -> Self {
        Self {
            source_id: source_id.into(),
            steps: Vec::new(),
            titles_found: 0,
            chapters_found: 0,
            pages_found: 0,
            sample_page_urls: Vec::new(),
            detected_format: None,
            branches: Vec::new(),
            error: None,
        }
    }

    /// Прогон успешен: без ошибки и все шаги зелёные.
    pub fn is_ok(&self) -> bool {
        self.error.is_none() && self.steps.iter().all(|s| s.ok)
    }

    fn step(&mut self, name: &'static str, started: Instant, ok: bool, detail: String) {
        self.steps.push(StepResult {
            name,
            ms: started.elapsed().as_millis(),
            ok,
            detail,
        });
    }

    fn fail(&mut self, name: &'static str, started: Instant, err: &SourceError) {
        let msg = err.to_string();
        self.step(name, started, false, msg.clone());
        self.error = Some(msg);
    }
}

async fn download_page(page: &PageInfo) -> Result<Vec<u8>, SourceError> {
    let client = http::default_client()?;
    let resp = http::request_with_retries(
        &client,
        reqwest::Method::GET,
        &page.url,
        None,
        Some(&page.headers),
        None,
        &http::RetryPolicy::default(),
    )
    .await?;
    let bytes = resp
        .bytes()
        .await
        .map_err(|e| SourceError::Http(page.url.clone(), format!("скачка не удалась :: {e}")))?;
    Ok(bytes.to_vec())
}

/// Полный pipeline одного источника на эталонном запросе (DoD-2).
pub async fn run_site_test(source_id: &str, query: &str, token: Option<String>) -> SiteTestReport {
    let mut report = SiteTestReport::new(source_id);
    let Some(src) = registry::create_source(source_id, token) else {
        report.error = Some(format!("неизвестный источник: {source_id}"));
        return report;
    };

    // 1. Поиск.
    let t = Instant::now();
    let results = match src.search(query, 5).await {
        Ok(r) => {
            report.step("search", t, true, format!("{} тайтлов", r.len()));
            r
        }
        Err(e) => {
            report.fail("search", t, &e);
            return report;
        }
    };
    report.titles_found = results.len();
    let Some(first) = results.first() else {
        report.error = Some(format!("поиск «{query}» ничего не нашёл"));
        return report;
    };

    if !src.can_download() {
        report.step(
            "chapters",
            Instant::now(),
            true,
            "meta-only источник — глав/страниц нет".into(),
        );
        return report;
    }

    // 2. Главы.
    let t = Instant::now();
    let chapters = match src.get_chapters(&first.manga_id).await {
        Ok(c) => {
            report.step("chapters", t, true, format!("{} глав", c.len()));
            c
        }
        Err(e) => {
            report.fail("chapters", t, &e);
            return report;
        }
    };
    report.chapters_found = chapters.len();
    // Ветки перевода, если источник их отдаёт.
    for ch in &chapters {
        let label = match (ch.branch_id.as_deref(), ch.team.as_str()) {
            (Some(bid), team) if !team.is_empty() => format!("{bid}: {team}"),
            (Some(bid), _) => bid.to_string(),
            (None, team) if !team.is_empty() => team.to_string(),
            _ => continue,
        };
        if !report.branches.contains(&label) {
            report.branches.push(label);
        }
    }
    let Some(chapter) = chapters.first() else {
        report.error = Some("глав не найдено".into());
        return report;
    };

    // 3. Страницы первой главы.
    let t = Instant::now();
    let pages = match src.get_pages(&first.manga_id, chapter).await {
        Ok(p) => {
            report.step("pages", t, true, format!("{} страниц", p.len()));
            p
        }
        Err(e) => {
            report.fail("pages", t, &e);
            return report;
        }
    };
    report.pages_found = pages.len();
    report.sample_page_urls = pages.iter().take(3).map(|p| p.url.clone()).collect();
    let Some(page) = pages.first() else {
        report.error = Some("страниц не найдено".into());
        return report;
    };

    // 4. Скачка первой страницы (в память) + детекция формата.
    let t = Instant::now();
    match download_page(page).await {
        Ok(bytes) => {
            let ext = convert::detect_ext(&bytes);
            report.detected_format = Some(ext.to_string());
            report.step(
                "download",
                t,
                true,
                format!("{} байт, формат {ext}", bytes.len()),
            );
        }
        Err(e) => report.fail("download", t, &e),
    }
    report
}
