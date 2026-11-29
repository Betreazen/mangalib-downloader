//! Формы IPC S1 для фронта (спека §11, таблица «Формы IPC S1» в плане).
//! Закреплены контракт-тестом в mangadl-tauri/tests/ipc_contract.rs:
//! S2 строит по ним фейковый IPC.
use serde::{Deserialize, Serialize};
use serde_json::Value;

use crate::UserInfo;

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct AuthStatus {
    pub signed_in: bool,
    pub user: Option<UserInfo>,
    pub nick: Option<String>,
    pub server: String,
    /// Время последнего успешного синка, unix-мс.
    pub last_sync: Option<i64>,
    pub pending: usize,
    /// Email аккаунта (маску «к***@gmail.com» строит фронт); `null` до первого синка.
    pub email: Option<String>,
}

/// Откуда берётся токен сайта (D43): личный вход, общий мастер или нужен вход.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum TokenOrigin {
    Personal,
    Master,
    None,
}

/// Строка экрана входов: один на каждый сайт реестра.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct TokenSource {
    pub source_id: String,
    pub origin: TokenOrigin,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct AuthDone {
    pub ok: bool,
    pub error: Option<String>,
    pub needs_nick: bool,
}

/// `error`: "offline" | "signed_out" | "upgrade_required" | текст для человека.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct SyncDone {
    pub pulled: usize,
    pub pushed: usize,
    pub error: Option<String>,
}

/// Сводка импорта v2 для экрана OnbImport.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct V2Summary {
    pub titles: usize,
    pub read: usize,
    pub bookmarks: usize,
    pub logins: usize,
    pub settings: usize,
    /// Сколько тайтлов отслеживается (tracked = true).
    pub tracked: usize,
    /// source_id из tokens.json v2, по алфавиту («Входы на MangaLib, ReManga…»).
    pub sites: Vec<String>,
    /// Корень библиотеки v2 (`<папка вывода>/Library`).
    pub path: String,
    /// Последний запуск v2: максимальный mtime state.json / tokens.json, мс.
    pub last_used_ms: Option<i64>,
}

/// Ответ `nick_check`: `error` — правила ника по-человечески, если нарушены.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct NickCheck {
    pub available: bool,
    pub error: Option<String>,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum HistoryKind {
    Search,
    Recent,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct HistoryItem {
    pub key: String,
    pub value: Value,
    pub updated_at: i64,
}

/// Коды ошибок IPC S1, которые фронт различает (остальное — текст).
pub const ERR_NOT_SIGNED_IN: &str = "not_signed_in";
pub const ERR_UNSYNCED_PREFIX: &str = "unsynced:";
pub const ERR_OFFLINE: &str = "offline";
pub const ERR_SIGNED_OUT: &str = "signed_out";
pub const ERR_UPGRADE: &str = "upgrade_required";
