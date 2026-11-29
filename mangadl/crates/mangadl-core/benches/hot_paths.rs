//! Бенчмарки горячих путей (этап 6 пайплайна rust-knowledge).
//! Контракт: после снятия базовой линии файл не меняется, иначе сравнение
//! «до/после» теряет смысл. Входы детерминированы (фиксированный LCG, без сети).
//!
//! Запуск: `cargo bench -p mangadl-core --bench hot_paths -- --save-baseline before`.

use std::hint::black_box;
use std::io::Cursor;

use criterion::{criterion_group, criterion_main, Criterion};
use mangadl_core::aggregator::Aggregator;
use mangadl_core::library::Library;
use mangadl_core::source::SearchResult;
use mangadl_core::{convert, http, reader, registry};

/// Синтетическая «страница манги» 1400×2000: светлый фон, тёмные штрихи-рамки
/// и шум растра. Реальные сканы в репозиторий не кладём (авторское право).
fn synthetic_page() -> image::DynamicImage {
    let (w, h) = (1400u32, 2000u32);
    let mut seed: u32 = 0x5eed_1234;
    let img = image::RgbImage::from_fn(w, h, |x, y| {
        seed = seed.wrapping_mul(1_664_525).wrapping_add(1_013_904_223);
        let noise = (seed >> 24) as u8 / 8;
        let frame = x % 350 < 6 || y % 500 < 6 || (x + y) % 97 < 2;
        let v = if frame { 20 + noise } else { 235 - noise };
        image::Rgb([v, v, v])
    });
    image::DynamicImage::ImageRgb8(img)
}

fn encoded(img: &image::DynamicImage, fmt: image::ImageFormat) -> Vec<u8> {
    let mut buf = Cursor::new(Vec::new());
    img.write_to(&mut buf, fmt).expect("кодируется");
    buf.into_inner()
}

fn bench_convert(c: &mut Criterion) {
    let page = synthetic_page();
    let png = encoded(&page, image::ImageFormat::Png);
    let webp = encoded(&page, image::ImageFormat::WebP);
    let mut g = c.benchmark_group("convert");
    g.sample_size(20);
    g.bench_function("png_to_jpeg", |b| {
        b.iter(|| convert::to_jpeg(black_box(&png), 95).expect("ok"))
    });
    g.bench_function("webp_to_jpeg", |b| {
        b.iter(|| convert::to_jpeg(black_box(&webp), 95).expect("ok"))
    });
    g.finish();
}

fn bench_client(c: &mut Criterion) {
    let mut g = c.benchmark_group("client");
    g.bench_function("default_client", |b| {
        b.iter(|| http::default_client().expect("клиент"))
    });
    // Источник = свой reqwest-клиент; так «поиск по всем» создаёт их на запрос.
    g.bench_function("create_source_mangalib", |b| {
        b.iter(|| registry::create_source(black_box("mangalib"), None).expect("есть"))
    });
    g.finish();
}

/// Библиотека 100 тайтлов × 40 глав × 15 страниц (пустые файлы: скан читает
/// только каталоги и имена).
fn bench_library(c: &mut Criterion) {
    let tmp = tempfile::tempdir().expect("tmp");
    let lib = Library::new(tmp.path().join("Library"));
    for t in 0..100 {
        let title = format!("Тайтл номер {t}");
        let dir = lib
            .ensure_title(&title, "mangalib", &format!("{t}--slug"), "", None)
            .expect("тайтл");
        for ch in 1..=40 {
            let ch_dir = dir.join(format!("Том 1 Глава {ch}"));
            std::fs::create_dir_all(&ch_dir).expect("глава");
            for p in 1..=15 {
                std::fs::write(ch_dir.join(format!("{p:03}.jpg")), b"").expect("стр");
            }
        }
    }
    let mut g = c.benchmark_group("library");
    g.sample_size(20);
    g.bench_function("scan_100x40x15", |b| {
        b.iter(|| reader::scan(black_box(&lib)))
    });
    let first = lib.title_dir("Тайтл номер 0");
    g.bench_function("chapter_list_40x15", |b| {
        b.iter(|| reader::chapter_list(black_box(&first)))
    });
    g.finish();
}

/// 14 источников × 10 результатов: 40 разных тайтлов в вариантах написания.
fn search_results() -> Vec<SearchResult> {
    let mut out = Vec::new();
    for s in 0..14 {
        for i in 0..10 {
            let n = (s * 3 + i) % 40;
            out.push(SearchResult {
                source_id: format!("src{s}"),
                manga_id: format!("{n}-{s}"),
                title: if s % 2 == 0 {
                    format!("Берсерк: Глава истории №{n}")
                } else {
                    format!("БЕРСЕРК — глава истории {n}!")
                },
                alt_titles: vec![format!("Berserk Story {n}"), format!("ベルセルク {n}")],
                ..Default::default()
            });
        }
    }
    out
}

fn bench_aggregator(c: &mut Criterion) {
    let results = search_results();
    c.bench_function("aggregator/group_140", |b| {
        b.iter(|| Aggregator::group(black_box(results.clone())))
    });
}

criterion_group!(
    benches,
    bench_convert,
    bench_client,
    bench_library,
    bench_aggregator
);
criterion_main!(benches);
