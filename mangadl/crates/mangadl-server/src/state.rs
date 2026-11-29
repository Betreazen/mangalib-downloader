//! Общее состояние сервера. Новые поля — через S1 (сообщить оркестратору);
//! модулям S3/S4 обычно хватает db, events и clock.
use std::sync::atomic::{AtomicI64, Ordering};
use std::sync::Arc;

use tokio::sync::broadcast;

use crate::auth::google::GoogleVerifier;
use crate::auth::RevokeHook;
use crate::config::Config;
use crate::crypto::TokenCipher;
use crate::db::Db;

/// События для подписчиков (SSE S3). Новые варианты добавляет владелец модуля.
#[derive(Clone, Debug, PartialEq)]
pub enum Event {
    /// Изменились записи пользователя; `device_id` — автор, ему эхо не нужно.
    RecordsChanged {
        user_id: String,
        seq: i64,
        device_id: String,
    },
}

/// Часы сервера: 0 — системное время, иначе подменённое тестом значение.
#[derive(Default)]
pub struct Clock(AtomicI64);

impl Clock {
    pub fn now_ms(&self) -> i64 {
        match self.0.load(Ordering::Relaxed) {
            0 => chrono::Utc::now().timestamp_millis(),
            fixed => fixed,
        }
    }

    pub fn set(&self, ms: i64) {
        self.0.store(ms, Ordering::Relaxed);
    }
}

pub struct Inner {
    pub db: Db,
    pub config: Config,
    pub google: GoogleVerifier,
    pub cipher: TokenCipher,
    pub events: broadcast::Sender<Event>,
    pub clock: Clock,
    /// Хуки `on_device_revoked` всех модулей (для `auth::revoke_device`).
    pub revoke_hooks: Vec<RevokeHook>,
}

#[derive(Clone)]
pub struct AppState(pub Arc<Inner>);

impl std::ops::Deref for AppState {
    type Target = Inner;

    fn deref(&self) -> &Inner {
        &self.0
    }
}

impl AppState {
    pub fn now_ms(&self) -> i64 {
        self.clock.now_ms()
    }
}
