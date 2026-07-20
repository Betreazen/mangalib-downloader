//! mangadl-core — ядро мультисорс-загрузчика (порт `mangalib_dl/sources/`).
//! Фаза 1: контракт (source, error) + движок (http, convert, package, storage,
//! download). Фаза 2: реестр + агрегатор + источники senkuro/*Lib + токены.
//! Фаза 3: остальные адаптеры (remanga/inkstory/mangadex/mangahub,
//! заглушки) + devtools (headless per-site прогон для test-source/doctor).
//! Фаза 4: service (оркестрация скачки глав для GUI: original/converted/CBZ).

pub mod aggregator;
pub mod bridge;
pub mod config;
pub mod convert;
pub mod devtools;
pub mod download;
pub mod error;
pub mod http;
pub mod package;
pub mod record;
pub mod registry;
pub mod service;
pub mod source;
pub mod sources;
pub mod storage;
pub mod tokens;

pub use aggregator::{normalize_title, AggregatedTitle, Aggregator, SourceMatch};
pub use bridge::{BridgeRequest, FetchSpec, HeadlessBridge, NoBridge};
pub use error::SourceError;
pub use source::{ChapterInfo, MangaSource, PageInfo, SearchResult, SourceStatus};
pub use storage::{FsStorage, OutputStorage};
