//! Состояние входов на сайты (D65 п.4): проверка `login_check`, кэш на
//! устройстве (`<config>/login_state.json`, на сервер не уходит), перепроверка
//! через ~20 с после старта и раз в 6 ч, событие `login://state` и одно
//! уведомление, когда вход на сайт протух.

use std::sync::Mutex;
use std::time::Duration;

use mangadl_core::login::{check_login, LoginState};
use serde::{Deserialize, Serialize};
use tauri::Emitter;

/// Строка экрана входов: состояние сайта + когда проверяли (unix-мс).
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct LoginRow {
    pub source_id: String,
    #[serde(flatten)]
    pub state: LoginState,
    pub checked_at: i64,
}

const FIRST_CHECK: Duration = Duration::from_secs(20);
const PERIOD: Duration = Duration::from_secs(6 * 3600);

/// Последние результаты (None — ещё не читали файл).
static CACHE: Mutex<Option<Vec<LoginRow>>> = Mutex::new(None);

fn cache_path() -> Option<std::path::PathBuf> {
    mangadl_core::tokens::config_dir().map(|d| d.join("login_state.json"))
}

pub(crate) fn now_ms() -> i64 {
    std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map(|d| d.as_millis() as i64)
        .unwrap_or_default()
}

/// Кэш без сети: для первого кадра экрана.
pub fn cached() -> Vec<LoginRow> {
    let mut c = CACHE.lock().unwrap_or_else(|p| p.into_inner());
    c.get_or_insert_with(|| {
        cache_path()
            .and_then(|p| std::fs::read(p).ok())
            .and_then(|b| serde_json::from_slice(&b).ok())
            .unwrap_or_default()
    })
    .clone()
}

/// Влить свежие строки в кэш; вернуть новый кэш и сайты, у которых вход
/// только что протух (раньше был не `Expired` или не проверялся).
pub fn merge(prev: &[LoginRow], fresh: Vec<LoginRow>) -> (Vec<LoginRow>, Vec<String>) {
    let expired = fresh
        .iter()
        .filter(|r| r.state == LoginState::Expired)
        .filter(|r| {
            !prev
                .iter()
                .any(|p| p.source_id == r.source_id && p.state == LoginState::Expired)
        })
        .map(|r| r.source_id.clone())
        .collect();
    let mut out: Vec<LoginRow> = prev
        .iter()
        .filter(|p| !fresh.iter().any(|f| f.source_id == p.source_id))
        .cloned()
        .collect();
    out.extend(fresh);
    (out, expired)
}

fn source_name(id: &str) -> String {
    mangadl_core::registry::source_meta()
        .into_iter()
        .find(|m| m.id == id)
        .map_or_else(|| id.to_string(), |m| m.name.to_string())
}

/// Проверить входы (все сайты реестра или `sources`), обновить кэш, разослать
/// `login://state` и уведомить о протухших. Возвращает весь кэш.
pub async fn check(app: &tauri::AppHandle, sources: Option<Vec<String>>) -> Vec<LoginRow> {
    let tokens = crate::account_hub::tokens();
    let ids = sources.unwrap_or_else(|| {
        mangadl_core::registry::source_meta()
            .into_iter()
            .map(|m| m.id.to_string())
            .collect()
    });
    let fresh = futures_join(ids.iter().map(|id| {
        let token = tokens.get(id).cloned();
        let id = id.clone();
        async move {
            let state = check_login(&id, token.as_deref()).await;
            LoginRow {
                source_id: id,
                state,
                checked_at: now_ms(),
            }
        }
    }))
    .await;
    apply(app, fresh)
}

/// Принять готовые результаты проверки (в т.ч. от окна входа): кэш, файл,
/// уведомление о протухших, событие `login://state`. Возвращает весь кэш.
pub fn apply(app: &tauri::AppHandle, fresh: Vec<LoginRow>) -> Vec<LoginRow> {
    // Слияние под одной блокировкой: параллельные проверки не теряют строки.
    let (rows, expired) = {
        let prev = cached();
        let mut c = CACHE.lock().unwrap_or_else(|p| p.into_inner());
        let (rows, expired) = merge(c.as_deref().unwrap_or(&prev), fresh);
        *c = Some(rows.clone());
        (rows, expired)
    };
    if let Some(p) = cache_path() {
        let body = serde_json::to_vec_pretty(&rows).unwrap_or_default();
        let written = p
            .parent()
            .map_or(Ok(()), std::fs::create_dir_all)
            .and_then(|_| std::fs::write(&p, &body));
        if let Err(e) = written {
            tracing::warn!(error = %e, "не записать login_state.json");
        }
    }
    if !expired.is_empty() {
        let names: Vec<String> = expired.iter().map(|id| source_name(id)).collect();
        crate::notify::show(
            app,
            &crate::notify::Note {
                title: format!("{}: вход истёк — войдите заново", names.join(", ")),
                body: "Настройки → «Сайты и 18+»".into(),
                route: Some("/settings/sites".into()),
            },
        );
    }
    let _ = app.emit("login://state", &rows);
    rows
}

/// Параллельно, но без новой зависимости: tokio-задачи по сайту.
async fn futures_join<F>(futs: impl Iterator<Item = F>) -> Vec<LoginRow>
where
    F: std::future::Future<Output = LoginRow> + Send + 'static,
{
    let handles: Vec<_> = futs.map(tauri::async_runtime::spawn).collect();
    let mut out = Vec::with_capacity(handles.len());
    for h in handles {
        if let Ok(r) = h.await {
            out.push(r);
        }
    }
    out
}

/// Фоновая перепроверка: через ~20 с после старта, затем раз в 6 ч.
pub fn spawn_loop(app: tauri::AppHandle) {
    tauri::async_runtime::spawn(async move {
        tokio::time::sleep(FIRST_CHECK).await;
        loop {
            check(&app, None).await;
            tokio::time::sleep(PERIOD).await;
        }
    });
}

/// Перепроверить один сайт в фоне (после save_token/захвата/выхода).
pub fn check_soon(app: &tauri::AppHandle, source_id: &str) {
    let (app, id) = (app.clone(), source_id.to_string());
    tauri::async_runtime::spawn(async move {
        check(&app, Some(vec![id])).await;
    });
}

/// Проверить входы сейчас: `sources` не задан — все сайты.
#[tauri::command]
pub async fn login_check(app: tauri::AppHandle, sources: Option<Vec<String>>) -> Vec<LoginRow> {
    tracing::debug!(ipc = "login_check", "IPC-команда");
    check(&app, sources).await
}

/// Последние результаты проверки без сети: строка на каждый сайт реестра.
/// Непроверенные — «вход не нужен» или `unknown` с `checked_at = 0`.
#[tauri::command]
pub fn login_states() -> Vec<LoginRow> {
    let cache = cached();
    mangadl_core::registry::source_meta()
        .into_iter()
        .map(|m| {
            cache
                .iter()
                .find(|r| r.source_id == m.id)
                .cloned()
                .unwrap_or_else(|| LoginRow {
                    source_id: m.id.to_string(),
                    state: if mangadl_core::login::needs_login(m.id) {
                        LoginState::Unknown {
                            reason: "ещё не проверяли".into(),
                        }
                    } else {
                        LoginState::NotNeeded
                    },
                    checked_at: 0,
                })
        })
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    fn row(id: &str, state: LoginState) -> LoginRow {
        LoginRow {
            source_id: id.into(),
            state,
            checked_at: 1,
        }
    }

    #[test]
    fn merge_reports_only_fresh_expiry_and_keeps_other_rows() {
        let prev = vec![
            row("mangalib", LoginState::Expired),
            row("remanga", LoginState::Valid { account: None }),
            row("senkuro", LoginState::NotNeeded),
        ];
        let fresh = vec![
            row("mangalib", LoginState::Expired),
            row("remanga", LoginState::Expired),
            row("comx", LoginState::Expired),
        ];
        let (rows, expired) = merge(&prev, fresh);
        // mangalib уже был протухшим — второй раз не уведомляем.
        assert_eq!(expired, vec!["remanga".to_string(), "comx".to_string()]);
        assert_eq!(rows.len(), 4);
        assert!(rows.iter().any(|r| r.source_id == "senkuro"));
    }
}
