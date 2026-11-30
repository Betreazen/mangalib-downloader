//! Headless-мост (docs/ARCHITECTURE.md, «Headless-мост»): абстракция «реальный браузер» для
//! шагов, которые не осилить reqwest'ом — JS-рендер SPA (mangahub; раньше и анти-бот
//! DDoS-Guard newmanga, закрыт 2026-11). Ядро объявляет только контракт; реализация —
//! `WebviewBridge` в mangadl-tauri (скрытое webview-окно).
//!
//! Мост один на приложение (одно скрытое окно), поэтому подключение — через
//! глобальную точку: GUI ставит его в `set_global` при старте, CLI не ставит,
//! и адаптеры без моста возвращают внятную ошибку «нужен headless-режим».
//! Так реестр/агрегатор/сервис не меняются вовсе (god-nodes не тронуты).

use std::sync::{Arc, OnceLock};

use async_trait::async_trait;

use crate::error::SourceError;

/// In-page fetch из контекста страницы (наследует куки и пройденный анти-бот).
/// Структурно, а не eval-строкой: CSP сайтов часто режет `eval`, а сценарий
/// ровно один — запрос к API сайта из его же origin.
#[derive(Clone, Debug)]
pub struct FetchSpec {
    /// Абсолютный или относительный (от origin страницы) URL запроса.
    pub url: String,
    pub method: String,
    pub headers: Vec<(String, String)>,
    pub body: Option<String>,
}

/// Запрос к мосту. Два режима: `fetch: None` — дождаться
/// отрисовки (`wait_selector`) и вернуть HTML документа; `fetch: Some` —
/// выполнить in-page fetch и вернуть тело ответа.
#[derive(Clone, Debug, Default)]
pub struct BridgeRequest {
    /// Куда навигировать (страница сайта: браузер сам проходит челлендж/JS).
    pub url: String,
    /// Ждать появления CSS-селектора (SPA дорисовывает DOM после load).
    pub wait_selector: Option<String>,
    pub fetch: Option<FetchSpec>,
    pub timeout_ms: u64,
}

/// Реальный браузер для одного шага адаптера. Реализация — в mangadl-tauri.
#[async_trait]
pub trait HeadlessBridge: Send + Sync {
    async fn run(&self, req: BridgeRequest) -> Result<String, SourceError>;
}

/// Единая ошибка «нужен браузер» для адаптеров без моста (чистый CLI).
pub fn headless_required(source: &str, step: &str) -> SourceError {
    SourceError::NotImplemented(
        source.into(),
        // Формулировка человеческая: эту ошибку видит пользователь на телефоне
        // и в CLI, где вебвью нет и не появится.
        format!("{step} — нужен встроенный браузер: шаг работает только в приложении для ПК"),
    )
}

/// Дефолт без браузера: `run()` всегда возвращает внятную ошибку.
pub struct NoBridge;

#[async_trait]
impl HeadlessBridge for NoBridge {
    async fn run(&self, _req: BridgeRequest) -> Result<String, SourceError> {
        Err(headless_required("headless-мост", "браузерный шаг"))
    }
}

static GLOBAL: OnceLock<Arc<dyn HeadlessBridge>> = OnceLock::new();

/// Установить мост приложения (Tauri зовёт при старте; повтор — no-op).
pub fn set_global(bridge: Arc<dyn HeadlessBridge>) {
    let _ = GLOBAL.set(bridge);
}

/// Мост приложения, если установлен. Адаптеры берут его в конструкторе;
/// тесты подменяют напрямую через `with_bridge` (глобаль не трогают).
pub fn global() -> Option<Arc<dyn HeadlessBridge>> {
    GLOBAL.get().cloned()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[tokio::test]
    async fn no_bridge_returns_explicit_error() {
        let err = NoBridge.run(BridgeRequest::default()).await.unwrap_err();
        assert!(matches!(err, SourceError::NotImplemented(..)));
        assert!(err.to_string().contains("браузер"), "{err}");
    }
}
