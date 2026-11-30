//! mangadl-core — ядро мультисорс-загрузчика (без Tauri и платформенных API).
//! Контракт (source, error) + движок (http, convert, package, storage,
//! download) + реестр/агрегатор + адаптеры сайтов + токены + headless-мост
//! (bridge) + service (оркестрация скачки: Library/<Тайтл>/<Глава>/NNN.jpg) +
//! library (manga.json/state.json) + devtools/record (per-site QA-прогоны и
//! golden-фикстуры). Архитектура — docs/ARCHITECTURE.md.

pub mod aggregator;
pub mod bridge;
pub mod config;
pub mod convert;
pub mod devtools;
pub mod download;
pub mod error;
pub mod http;
pub mod inventory;
pub mod library;
pub mod library_move;
pub mod login;
pub mod package;
pub mod reader;
pub mod record;
pub mod registry;
pub mod remote;
pub mod service;
pub mod session_jar;
pub mod source;
pub mod sources;
pub mod storage;
pub mod tokens;
pub mod top;
pub mod tracker;

pub use aggregator::{normalize_title, AggregatedTitle, Aggregator, SourceMatch};
pub use bridge::{BridgeRequest, FetchSpec, HeadlessBridge, NoBridge};
pub use error::SourceError;
pub use library::{merge_states, Library, MangaMeta, TitleState};
pub use source::{ChapterInfo, MangaSource, PageInfo, SearchResult, SourceStatus};
pub use storage::{FsStorage, OutputStorage};
