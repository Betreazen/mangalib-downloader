//! Dev-инструменты тестирования источников:
//! headless-прогон полного pipeline одного сайта —
//! search → get_chapters → get_pages → скачка первой страницы.
//! Точечные шаги (Search/Chapters/Pages only), превью первой страницы,
//! doctor и запись фикстур — общие для CLI (test-source/test-all/record/doctor)
//! и QA-панели Tauri (IPC `dev_*`).

use std::collections::HashMap;
use std::path::PathBuf;
use std::time::Instant;

use base64::Engine;
use serde::{Deserialize, Serialize};

use crate::convert;
use crate::error::SourceError;
use crate::http;
use crate::record;
use crate::registry;
use crate::source::{PageInfo, SourceStatus};

/// Итог одного шага pipeline.
#[derive(Debug, Serialize)]
pub struct StepResult {
    pub name: &'static str,
    pub ms: u128,
    pub ok: bool,
    pub detail: String,
}

/// До какого шага гнать pipeline («Search only / Chapters only / Pages only»
/// в QA-панели); по умолчанию — полный прогон со скачкой.
#[derive(Clone, Copy, Debug, Default, Deserialize, PartialEq, Eq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum StopAfter {
    Search,
    Chapters,
    Pages,
    #[default]
    Download,
}

/// Опции прогона (IPC `dev_run_site_test(source_id, query, opts)`).
#[derive(Clone, Copy, Debug, Default, Deserialize)]
#[serde(default)]
pub struct TestOpts {
    pub stop_after: StopAfter,
    /// Собрать base64-превью первой скачанной страницы (для QA-панели).
    pub preview: bool,
}

/// Отчёт per-site прогона.
#[derive(Debug, Serialize)]
pub struct SiteTestReport {
    pub source_id: String,
    pub steps: Vec<StepResult>,
    pub titles_found: usize,
    pub chapters_found: usize,
    pub pages_found: usize,
    pub sample_page_urls: Vec<String>,
    /// Маленький PNG для UI — видно, что скачалась картинка, а не заглушка.
    pub first_page_preview_b64: Option<String>,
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
            first_page_preview_b64: None,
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

/// Уменьшенное PNG-превью картинки для QA-панели (None — не декодировалось,
/// например AVIF без фичи `avif` или обфусцированные байты).
fn png_preview_b64(bytes: &[u8]) -> Option<String> {
    let img = image::load_from_memory(bytes).ok()?;
    let thumb = img.thumbnail(240, 240);
    let mut buf = Vec::new();
    thumb
        .write_to(&mut std::io::Cursor::new(&mut buf), image::ImageFormat::Png)
        .ok()?;
    Some(base64::engine::general_purpose::STANDARD.encode(buf))
}

/// Итог шага «каталог» (Ф4, `catalog_top`) как (ok, детали).
/// Отдельная чистая функция — единственная ветвящаяся логика шага.
fn catalog_step(result: &Result<Vec<crate::source::CatalogEntry>, SourceError>) -> (bool, String) {
    match result {
        Ok(entries) => match entries.first() {
            Some(top) => (
                true,
                format!(
                    "{} записей, топ-1: {} ({}/{}, голосов {})",
                    entries.len(),
                    top.title,
                    top.rating,
                    top.rating_scale,
                    top.votes
                ),
            ),
            None => (false, "каталог пуст".into()),
        },
        // Каталог реализуют не все источники — это не поломка.
        Err(SourceError::NotImplemented(..)) => {
            (true, "каталога нет (не участвует в топ-100)".into())
        }
        Err(e) => (false, e.to_string()),
    }
}

/// Pipeline одного источника на эталонном запросе; `opts` управляет
/// глубиной прогона и превью.
pub async fn run_site_test(
    source_id: &str,
    query: &str,
    token: Option<String>,
    opts: TestOpts,
) -> SiteTestReport {
    let mut report = SiteTestReport::new(source_id);
    let Some(src) = registry::create_source(source_id, token) else {
        report.error = Some(format!("неизвестный источник: {source_id}"));
        return report;
    };

    // 0. Каталог (Ф4). Живой регресс топ-100: у mangalib/remanga/senkuro шаг
    //    обязан быть зелёным, остальные отвечают «каталога нет» без сети.
    let t = Instant::now();
    let (ok, detail) = catalog_step(&src.catalog_top(5).await);
    report.step("catalog", t, ok, detail);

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
    if results.is_empty() {
        report.error = Some(format!("поиск «{query}» ничего не нашёл"));
        return report;
    }
    if opts.stop_after == StopAfter::Search {
        return report;
    }

    if !src.can_download() {
        report.step(
            "chapters",
            Instant::now(),
            true,
            "meta-only источник — глав/страниц нет".into(),
        );
        return report;
    }

    // 2–4 по тайтлам-кандидатам: сайты держат в выдаче тайтлы, которые сами
    // же удалили (страница 404) или закрыли. Смоук проверяет адаптер, а не
    // конкретный тайтл: берём первый, что проходит целиком, пропущенные
    // называем шагом «title». Провал всех — отчёт первого (самого релевантного).
    // ponytail: не больше 3 попыток — у мёртвого сайта каждая стоит ретраев.
    let t = Instant::now();
    let mut skipped = Vec::new();
    let mut first_fail = None;
    let mut passed = None;
    for title in results.iter().take(MAX_TITLE_PROBES) {
        let probe = probe_title(src.as_ref(), &title.manga_id, opts).await;
        if probe.is_ok() {
            passed = Some(probe);
            break;
        }
        let err = probe.error.as_deref().unwrap_or("не ок");
        skipped.push(format!("{}: {err}", title.manga_id));
        first_fail.get_or_insert(probe);
    }
    let Some(probe) = passed.or(first_fail) else {
        return report; // results непуст — недостижимо
    };
    if probe.is_ok() && !skipped.is_empty() {
        report.step(
            "title",
            t,
            true,
            format!("пропущены — {}", skipped.join("; ")),
        );
    }
    report.steps.extend(probe.steps);
    SiteTestReport {
        steps: report.steps,
        titles_found: report.titles_found,
        ..probe
    }
}

/// Сколько тайтлов выдачи смоук пробует, прежде чем признать сайт сломанным.
const MAX_TITLE_PROBES: usize = 3;

/// Шаги 2–4 (главы → страницы → скачка) для одного тайтла — частичный отчёт.
async fn probe_title(
    src: &dyn crate::source::MangaSource,
    manga_id: &str,
    opts: TestOpts,
) -> SiteTestReport {
    let mut report = SiteTestReport::new(src.id());

    // 2. Главы.
    let t = Instant::now();
    let chapters = match src.get_chapters(manga_id).await {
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
    if chapters.is_empty() {
        report.error = Some("глав не найдено".into());
        return report;
    }
    if opts.stop_after == StopAfter::Chapters {
        return report;
    }

    // 3+4. Страницы + скачка. Первая глава часто «том 1 / глава 0» (служебный
    //    тизер без картинок) или старый скан с удалёнными картинками на CDN, а
    //    последняя бывает платным ранним доступом. Поэтому смоук пробует
    //    несколько глав-кандидатов (середина обычно свободна и доступна, затем
    //    свежая и первая) и берёт первую, что даёт непустые страницы И реально
    //    скачивается. Это отражает рабочие главы адаптера, а не крайние случаи.
    let mut cand: Vec<usize> = Vec::new();
    for ix in [chapters.len() / 2, chapters.len() - 1, 0] {
        if !cand.contains(&ix) {
            cand.push(ix);
        }
    }
    let t = Instant::now();
    let mut best_pages: Vec<PageInfo> = Vec::new();
    let mut last_err: Option<SourceError> = None;
    let mut downloaded: Option<Vec<u8>> = None;
    for &ix in &cand {
        let pages = match src.get_pages(manga_id, &chapters[ix]).await {
            Ok(p) => p,
            Err(e) => {
                last_err = Some(e);
                continue;
            }
        };
        if pages.is_empty() {
            continue;
        }
        // Запоминаем страницы лучшего кандидата (на случай, если скачка везде упадёт).
        if best_pages.is_empty() {
            best_pages = pages.clone();
        }
        if opts.stop_after == StopAfter::Pages {
            best_pages = pages;
            break;
        }
        match download_page(&pages[0]).await {
            Ok(bytes) => {
                best_pages = pages;
                downloaded = Some(bytes);
                last_err = None;
                break;
            }
            Err(e) => last_err = Some(e),
        }
    }

    // Шаг «страницы».
    if best_pages.is_empty() {
        match last_err.take() {
            Some(e) => report.fail("pages", t, &e),
            None => {
                report.step("pages", t, true, "0 страниц".into());
                report.error = Some("страниц не найдено".into());
            }
        }
        return report;
    }
    report.step("pages", t, true, format!("{} страниц", best_pages.len()));
    report.pages_found = best_pages.len();
    report.sample_page_urls = best_pages.iter().take(3).map(|p| p.url.clone()).collect();
    if opts.stop_after == StopAfter::Pages {
        return report;
    }

    // Шаг «скачка».
    let t = Instant::now();
    match downloaded {
        Some(bytes) => {
            // comx отдаёт главу ZIP-архивом (одна «страница» = архив): для
            // честного превью/формата распаковываем и берём первую картинку —
            // ровно как это делает пайплайн скачивания (download.rs).
            let (sample, note) = if crate::download::is_zip(&bytes) {
                match crate::download::unzip_images(&bytes)
                    .ok()
                    .and_then(|mut v| (!v.is_empty()).then(|| v.remove(0)))
                {
                    Some(img) => (img, " (из ZIP-архива)"),
                    None => (bytes.clone(), " (ZIP без картинок)"),
                }
            } else {
                (bytes.clone(), "")
            };
            let ext = convert::detect_ext(&sample);
            report.detected_format = Some(ext.to_string());
            report.step(
                "download",
                t,
                true,
                format!("{} байт, формат {ext}{note}", sample.len()),
            );
            if opts.preview {
                report.first_page_preview_b64 = png_preview_b64(&sample);
            }
        }
        None => {
            let e = last_err
                .unwrap_or_else(|| SourceError::Http(src.id().into(), "скачка не удалась".into()));
            report.fail("download", t, &e);
        }
    }
    report
}

/// Строка отчёта `doctor` — общая для CLI и GUI-вкладки.
#[derive(Debug, Serialize)]
pub struct DoctorRow {
    pub id: String,
    pub status: SourceStatus,
    pub ms: u128,
    /// skip — заглушка, прогон не выполнялся.
    pub skipped: bool,
    pub ok: bool,
    pub message: String,
    /// Регресс: упал источник со статусом verified (двигает exit-код).
    pub verified_failure: bool,
}

/// Запасной запрос doctor: тайтла из основного запроса может не быть в каталоге
/// сайта (mangabuff снял «Наруто»), и пустой ответ на него — не поломка сайта.
const DOCTOR_FALLBACK_QUERY: &str = "ван пис";

/// Пробный поиск doctor: пустой ответ → ещё один запрос. Ошибка сайта — сразу.
/// Запрос передаётся владеющей строкой: с `&str` future замыкания получает
/// HRTB-время жизни и перестаёт быть Send (ломает Tauri-команду doctor).
async fn doctor_probe<F, Fut>(search: F, query: &str) -> Result<String, String>
where
    F: Fn(String) -> Fut,
    Fut: std::future::Future<Output = Result<usize, SourceError>>,
{
    for q in [query, DOCTOR_FALLBACK_QUERY] {
        match search(q.to_string()).await {
            Ok(0) => continue,
            Ok(n) if q == query => return Ok(format!("ok ({n} тайтл)")),
            Ok(n) => return Ok(format!("ok ({n} тайтл, по «{q}»)")),
            Err(e) => return Err(e.to_string()),
        }
    }
    Err("пустой ответ поиска".into())
}

/// Мёртвые для HTTP сайты: doctor их не опрашивает, иначе ждёт таймаут
/// (inkstory — 5–6 с на мёртвом DNS). Адресно (`test-source`, QA) — работают (D55).
const DOCTOR_SKIP: &[(&str, &str)] = &[("inkstory", "skip (мёртв: DNS + Anubis, 2026-11-29)")];

/// Health-чек всех источников лёгким поиском: stub → skip, unverified → warn.
pub async fn run_doctor(tokens: &HashMap<String, String>, query: &str) -> Vec<DoctorRow> {
    let mut rows = Vec::new();
    for m in registry::source_meta() {
        let skip = if m.status == SourceStatus::Stub {
            Some("skip (заглушка)")
        } else {
            DOCTOR_SKIP
                .iter()
                .find(|(id, _)| *id == m.id)
                .map(|(_, why)| *why)
        };
        if let Some(why) = skip {
            rows.push(DoctorRow {
                id: m.id.into(),
                status: m.status,
                ms: 0,
                skipped: true,
                ok: false,
                message: why.into(),
                verified_failure: false,
            });
            continue;
        }
        let src = registry::create_source(m.id, tokens.get(m.id).cloned())
            .expect("id из реестра создаётся");
        let started = Instant::now();
        let outcome = doctor_probe(
            |q: String| {
                let src = &src;
                async move { src.search(&q, 1).await.map(|r| r.len()) }
            },
            query,
        )
        .await;
        let ms = started.elapsed().as_millis();
        let (ok, message) = match outcome {
            Ok(msg) => (true, msg),
            Err(msg) => (false, msg.chars().take(100).collect()),
        };
        rows.push(DoctorRow {
            id: m.id.into(),
            status: m.status,
            ms,
            skipped: false,
            ok,
            message,
            verified_failure: !ok && m.status == SourceStatus::Verified,
        });
    }
    rows
}

/// Полный прогон с записью сырых ответов в фикстуры (CLI `record`,
/// кнопка «Save as fixture» в QA-панели). Возвращает отчёт и пути файлов.
pub async fn record_site(
    source_id: &str,
    query: &str,
    token: Option<String>,
    fixtures_dir: &std::path::Path,
) -> (SiteTestReport, std::io::Result<Vec<PathBuf>>) {
    record::start();
    let report = run_site_test(source_id, query, token, TestOpts::default()).await;
    let recorded = record::take();
    let saved = record::save(source_id, &recorded, fixtures_dir);
    (report, saved)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[tokio::test]
    async fn doctor_probe_falls_back_only_on_empty_result() {
        // Основной запрос пуст → запасной находит: ok с пометкой запроса.
        let empty_then_found =
            |q: String| async move { Ok(usize::from(q == DOCTOR_FALLBACK_QUERY)) };
        assert_eq!(
            doctor_probe(empty_then_found, "naruto").await,
            Ok(format!("ok (1 тайтл, по «{DOCTOR_FALLBACK_QUERY}»)"))
        );
        // Оба пусты → «пустой ответ»; ошибка сайта не маскируется запасным запросом.
        assert_eq!(
            doctor_probe(|_| async { Ok(0) }, "naruto").await,
            Err("пустой ответ поиска".into())
        );
        let calls = std::sync::atomic::AtomicUsize::new(0);
        let failing = |_| {
            calls.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
            async { Err(SourceError::Http("x".into(), "HTTP 404".into())) }
        };
        assert_eq!(
            doctor_probe(failing, "naruto").await,
            Err("x: сеть/HTTP: HTTP 404".into())
        );
        assert_eq!(calls.into_inner(), 1);
        assert_eq!(
            doctor_probe(|_| async { Ok(2) }, "naruto").await,
            Ok("ok (2 тайтл)".into())
        );
    }

    #[test]
    fn test_opts_deserialize_from_panel_json() {
        // Контракт с QA-панелью: snake_case-имена шагов + дефолты.
        let opts: TestOpts =
            serde_json::from_str(r#"{"stop_after":"search","preview":true}"#).expect("разбор");
        assert_eq!(opts.stop_after, StopAfter::Search);
        assert!(opts.preview);
        let opts: TestOpts = serde_json::from_str("{}").expect("дефолты");
        assert_eq!(opts.stop_after, StopAfter::Download);
        assert!(!opts.preview);
    }

    #[test]
    fn catalog_step_marks_missing_catalog_ok_and_empty_one_broken() {
        use crate::source::CatalogEntry;
        let entry = CatalogEntry {
            source_id: "mangalib".into(),
            manga_id: "x".into(),
            title: "Берсерк".into(),
            alt_titles: vec![],
            cover: String::new(),
            url: String::new(),
            rating: 9.2,
            rating_scale: 10.0,
            votes: 41000,
            adult: None,
        };
        let (ok, detail) = catalog_step(&Ok(vec![entry]));
        assert!(ok);
        assert!(detail.contains("Берсерк"));
        // Источник без каталога — не регресс.
        let (ok, _) = catalog_step(&Err(SourceError::NotImplemented(
            "x".into(),
            "каталог".into(),
        )));
        assert!(ok);
        // Пустой каталог и сетевая ошибка — регресс.
        assert!(!catalog_step(&Ok(vec![])).0);
        assert!(!catalog_step(&Err(SourceError::Http("x".into(), "500".into()))).0);
    }

    #[test]
    fn preview_encodes_png() {
        // 2x2 PNG через image → превью собирается и является base64.
        let mut buf = Vec::new();
        image::DynamicImage::new_rgb8(2, 2)
            .write_to(&mut std::io::Cursor::new(&mut buf), image::ImageFormat::Png)
            .expect("png пишется");
        let b64 = png_preview_b64(&buf).expect("превью есть");
        assert!(!b64.is_empty());
        assert!(png_preview_b64(b"not an image").is_none());
    }
}
