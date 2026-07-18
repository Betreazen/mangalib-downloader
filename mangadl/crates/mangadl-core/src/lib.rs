//! mangadl-core — ядро мультисорс-загрузчика (порт `mangalib_dl/sources/`).
//! Фаза 1: контракт (source, error) + движок (http, convert, package, storage,
//! download). Фаза 2: реестр + агрегатор + источники senkuro/*Lib + токены.
//! Остальные адаптеры — Фаза 3 по TZ.md.

pub mod aggregator;
pub mod config;
pub mod convert;
pub mod download;
pub mod error;
pub mod http;
pub mod package;
pub mod registry;
pub mod source;
pub mod sources;
pub mod storage;
pub mod tokens;

pub use aggregator::{normalize_title, AggregatedTitle, Aggregator, SourceMatch};
pub use error::SourceError;
pub use source::{ChapterInfo, MangaSource, PageInfo, SearchResult, SourceStatus};
pub use storage::{FsStorage, OutputStorage};
