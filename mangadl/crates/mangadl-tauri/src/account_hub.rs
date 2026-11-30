//! Активный аккаунт устройства и фоновый синк (спека S1 §5, §11, D16).
//! Глобальный: IPC-команды ядра зовут `tokens()`/`hub()` без `State`.
//! Без входа состояние и токены работают по-старому (v2-файлы) — старый
//! Svelte-UI и smoke-сценарии стенда не ломаются до React (S2).
use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::sync::{Arc, LazyLock, Mutex, RwLock};
use std::time::Duration;

use mangadl_account::{client::SyncClient, reports::ReportBuffer, Account};
use mangadl_sync::ipc::SyncDone;
use mangadl_sync::UserInfo;
use tokio::sync::Notify;

pub const APP_VERSION: &str = env!("CARGO_PKG_VERSION");
const PERIOD: Duration = Duration::from_secs(120);
const DEBOUNCE: Duration = Duration::from_secs(2);
const MIN_BACKOFF: Duration = Duration::from_secs(5);
const MAX_BACKOFF: Duration = Duration::from_secs(300);
const FLUSH_TIMEOUT: Duration = Duration::from_secs(15);

pub struct Active {
    pub account: Account,
    pub client: SyncClient,
    pub user: UserInfo,
    pub server: String,
}

#[derive(Default)]
struct Dirs {
    data: Option<PathBuf>,
    config: Option<PathBuf>,
}

#[derive(Default)]
pub struct AccountHub {
    active: RwLock<Option<Arc<Active>>>,
    dirs: RwLock<Dirs>,
    wake: Notify,
    changed: Notify,
    pub reports: ReportBuffer,
    pub login_cancel: Mutex<Option<tokio::sync::oneshot::Sender<()>>>,
    /// Папка вывода от фронта (`set_output_root`): переписать uid по алиасам.
    pub output_root: Mutex<Option<String>>,
    /// Будит задачу SSE (S3) при смене аккаунта; единственный ждущий —
    /// `spawn_events`, поэтому notify_one (разрешение не теряется).
    events_wake: Notify,
}

static HUB: LazyLock<AccountHub> = LazyLock::new(AccountHub::default);

pub fn hub() -> &'static AccountHub {
    &HUB
}

/// Адрес сервера (спека §16): env процесса → вшитое при сборке → локальный S1.
pub fn server_url() -> String {
    server_with_source().0
}

/// Адрес сервера и откуда он: `env` | `built` | `default` (диагностика релиза).
pub fn server_with_source() -> (String, &'static str) {
    if let Some(s) = std::env::var("MANGADL_SERVER")
        .ok()
        .filter(|s| !s.is_empty())
    {
        return (s, "env");
    }
    match option_env!("MANGADL_SERVER").filter(|s| !s.is_empty()) {
        Some(s) => (s.into(), "built"),
        None => ("http://127.0.0.1:8787".into(), "default"),
    }
}

/// Постоянный id установки (Q-S4-2): создаётся один раз, вне папки аккаунта.
pub fn install_id_in(config_dir: &Path) -> Option<String> {
    let path = config_dir.join("install_id");
    if let Ok(s) = std::fs::read_to_string(&path) {
        return Some(s.trim().to_string());
    }
    let id = uuid::Uuid::now_v7().to_string();
    std::fs::create_dir_all(config_dir).ok()?;
    std::fs::write(&path, &id).ok()?;
    Some(id)
}

impl AccountHub {
    /// Папки приложения; под MANGADL_HOME (D47) всё уходит в него.
    pub fn init_dirs(&self, app_data: Option<PathBuf>, app_config: Option<PathBuf>) {
        let home = mangadl_core::tokens::home_override();
        *self.dirs.write().unwrap_or_else(|p| p.into_inner()) = Dirs {
            data: home.as_ref().map(|h| h.join("app-data")).or(app_data),
            config: home.map(|h| h.join("config")).or(app_config),
        };
    }

    pub fn accounts_dir(&self) -> Option<PathBuf> {
        let d = self.dirs.read().unwrap_or_else(|p| p.into_inner());
        d.data.as_ref().map(|d| d.join("accounts"))
    }

    pub fn install_id(&self) -> Option<String> {
        let d = self.dirs.read().unwrap_or_else(|p| p.into_inner());
        install_id_in(d.config.as_ref()?)
    }

    pub fn active(&self) -> Option<Arc<Active>> {
        self.active
            .read()
            .unwrap_or_else(|p| p.into_inner())
            .clone()
    }

    pub fn require(&self) -> Result<Arc<Active>, String> {
        self.active()
            .ok_or_else(|| mangadl_sync::ipc::ERR_NOT_SIGNED_IN.to_string())
    }

    pub fn set(&self, a: Option<Arc<Active>>) {
        *self.active.write().unwrap_or_else(|p| p.into_inner()) = a;
        self.wake.notify_one();
        self.events_wake.notify_one();
    }

    /// Локальное изменение: синк через 2 с тишины (D16).
    pub fn kick(&self) {
        self.changed.notify_one();
    }

    /// Внеочередной синк (sync_now, фокус окна).
    pub fn sync_soon(&self) {
        self.wake.notify_one();
    }

    /// «Последний синк перед выходом» (спека §16): updater S4 зовёт перед
    /// установкой. Без входа и без сети — Ok(false), не дольше 15 с.
    pub async fn flush(&self) -> Result<bool, String> {
        let Some(a) = self.active() else {
            return Ok(false);
        };
        match tokio::time::timeout(FLUSH_TIMEOUT, a.client.flush(&a.account)).await {
            Ok(r) => r.map_err(|e| crate::commands_s1::human(&e)),
            Err(_) => Ok(false),
        }
    }
}

// ---------- Токены сайтов: аккаунт, иначе v2-файл ----------

/// Приёмник ротации сессии сайта (ядро, `session_jar`): сервер обновил куки
/// (ReadManga ротирует remember-me через `Set-Cookie`). Сохраняем, только если в
/// хранилище всё ещё прежнее значение — иначе гостевой jar окна входа или
/// устаревший jar перетёр бы свежий вход.
pub fn persist_rotation(source_id: &str, prev: &str, next: &str) {
    if tokens().get(source_id).map(|t| t.trim()) != Some(prev.trim()) {
        tracing::debug!(source = %source_id, "ротация не для сохранённого входа — не пишу");
        return;
    }
    match save_token(source_id, next) {
        Ok(()) => tracing::debug!(source = %source_id, "сохранил обновлённые куки сессии"),
        Err(e) => tracing::warn!(source = %source_id, error = %e, "не сохранить куки сессии"),
    }
}

/// Эффективные токены для источников: из аккаунта (личный, иначе мастер),
/// без входа — `tokens.json` v2.
pub fn tokens() -> HashMap<String, String> {
    match hub().active() {
        Some(a) => a.account.effective_tokens().unwrap_or_default(),
        None => mangadl_core::tokens::load_tokens(),
    }
}

pub fn save_token(source_id: &str, token: &str) -> Result<(), String> {
    match hub().active() {
        Some(a) => {
            a.account
                .save_site_token(source_id, token)
                .map_err(|e| e.to_string())?;
            let _ = a.account.write_tokens_cache();
            hub().kick();
            Ok(())
        }
        None => mangadl_core::tokens::save_token(source_id, token).map_err(|e| e.to_string()),
    }
}

pub fn clear_token(source_id: &str) -> Result<(), String> {
    match hub().active() {
        Some(a) => {
            a.account
                .clear_site_token(source_id)
                .map_err(|e| e.to_string())?;
            let _ = a.account.write_tokens_cache();
            hub().kick();
            Ok(())
        }
        None => mangadl_core::tokens::clear_token(source_id).map_err(|e| e.to_string()),
    }
}

/// Откуда токен у каждого сайта реестра (D43). Без входа: есть в tokens.json — личный.
pub fn token_sources() -> Vec<mangadl_sync::ipc::TokenSource> {
    use mangadl_sync::ipc::{TokenOrigin, TokenSource};
    let active = hub().active();
    let v2 = mangadl_core::tokens::load_tokens();
    mangadl_core::registry::source_meta()
        .into_iter()
        .map(|m| {
            let origin = match &active {
                Some(a) => a.account.token_origin(m.id).unwrap_or(TokenOrigin::None),
                None if v2.contains_key(m.id) => TokenOrigin::Personal,
                None => TokenOrigin::None,
            };
            TokenSource {
                source_id: m.id.into(),
                origin,
                device_local: mangadl_core::session_jar::device_local(m.id),
            }
        })
        .collect()
}

/// Сайты с личным логином (сами токены фронту не отдаём).
pub fn token_ids() -> Vec<String> {
    match hub().active() {
        Some(a) => a.account.site_token_ids().unwrap_or_default(),
        None => {
            let mut ids: Vec<String> = mangadl_core::tokens::load_tokens().into_keys().collect();
            ids.sort();
            ids
        }
    }
}

// ---------- Восстановление и цикл синка ----------

/// Аккаунт из `accounts/last.json` + сессии. Офлайн работает без сервера (D6).
pub fn restore() -> Option<Arc<Active>> {
    let base = hub().accounts_dir()?;
    let last: serde_json::Value =
        serde_json::from_slice(&std::fs::read(base.join("last.json")).ok()?).ok()?;
    let user_id = last["user_id"].as_str()?.to_string();
    let server = last["server"].as_str()?.to_string();
    let session = crate::session_store::load(&server, &user_id)?;
    let dir = base.join(&user_id);
    let device_id = std::fs::read_to_string(dir.join("device_id")).ok()?;
    let account = Account::open(&dir, device_id.trim()).ok()?;
    let nick = account.meta_get("nick").ok().flatten();
    Some(Arc::new(Active {
        client: SyncClient::new(&server, &session, APP_VERSION),
        account,
        user: UserInfo { id: user_id, nick },
        server,
    }))
}

/// Итог синка + новый ник, если его сменили на другом устройстве.
async fn sync_once(
    a: &Active,
) -> Result<(SyncDone, Option<String>), mangadl_account::AccountError> {
    let out = a.client.sync(&a.account).await?;
    if let Some(root) = hub()
        .output_root
        .lock()
        .unwrap_or_else(|p| p.into_inner())
        .clone()
    {
        let lib = mangadl_core::Library::new(&root);
        for al in &out.aliases {
            if let Some(dir) = lib.dir_by_uid(&al.from) {
                let _ = lib.set_uid(&dir, &al.to);
            }
        }
    }
    let _ = a.client.fetch_master(&a.account).await;
    // Email для auth_status (маску строит фронт): один раз, после входа.
    if a.account.meta_get("email").ok().flatten().is_none() {
        if let Ok(me) = a.client.me().await {
            let _ = a.account.meta_set("email", &me.email);
        }
    }
    let _ = a.account.write_tokens_cache();
    let reports_off = a
        .account
        .settings_get()
        .ok()
        .and_then(|s| s.get("reports").cloned())
        == Some(serde_json::json!(false));
    let items = hub().reports.drain(APP_VERSION);
    if !reports_off {
        let _ = a.client.send_reports(&items).await;
    }
    let done = SyncDone {
        pulled: out.pulled,
        pushed: out.pushed,
        error: None,
    };
    Ok((done, out.nick_changed))
}

/// Фоновый цикл: старт, правка (дебаунс 2 с), фокус/sync_now, таймер 2 мин;
/// ошибка — экспоненциальная пауза 5 с … 5 мин, outbox копится. Итог каждого
/// прохода — событие `sync://done`; ник, сменённый на другом устройстве, —
/// событие `auth://nick` (строка).
pub fn spawn_loop(app: tauri::AppHandle) {
    use tauri::Emitter;
    tauri::async_runtime::spawn(async move {
        let hub = hub();
        let mut backoff = Duration::ZERO;
        loop {
            if let Some(a) = hub.active() {
                let done = match sync_once(&a).await {
                    Ok((d, nick)) => {
                        backoff = Duration::ZERO;
                        emit_tracker_hints(&app, &a);
                        if let Some(n) = nick {
                            let _ = app.emit("auth://nick", n);
                        }
                        d
                    }
                    Err(e) => {
                        backoff = (backoff * 2).clamp(MIN_BACKOFF, MAX_BACKOFF);
                        SyncDone {
                            error: Some(crate::commands_s1::human(&e)),
                            ..SyncDone::default()
                        }
                    }
                };
                let _ = app.emit("sync://done", done);
            }
            let wait = if backoff.is_zero() { PERIOD } else { backoff };
            // ponytail: правка во время 2-секундной паузы её не продлевает —
            // при потоке правок синк раз в 2 с, этого хватает.
            tokio::select! {
                _ = tokio::time::sleep(wait) => {}
                _ = hub.wake.notified() => {}
                _ = async { hub.changed.notified().await; tokio::time::sleep(DEBOUNCE).await } => {}
            }
        }
    });
}

/// Подсказки серверного трекера после синка (S3 §6.2) → событие
/// `tracker://hints` (`[{uid, source_id, manga_id, new}]`). Решение
/// «качать или уведомить» (`autodl::decide`) и уведомление — S4.
fn emit_tracker_hints(app: &tauri::AppHandle, a: &Active) {
    use tauri::Emitter;
    match mangadl_account::tracker_hints::take_hints(&a.account) {
        Ok(h) if !h.is_empty() => {
            tracing::info!(count = h.len(), "трекер сервера: новые главы");
            let _ = app.emit("tracker://hints", h);
        }
        Ok(_) => {}
        Err(e) => tracing::warn!(error = %e, "подсказки трекера не прочитаны"),
    }
}

/// Приёмник SSE (S3 §6.1): пока есть вход — поток `/v1/events` активного
/// аккаунта; событие «есть новое» → внеочередной синк. Смена аккаунта
/// перезапускает подписку; 401/426 — ждать следующей смены.
pub fn spawn_events() {
    use mangadl_account::events::{cursor_of, listen, Signal};
    tauri::async_runtime::spawn(async move {
        let hub = hub();
        loop {
            let Some(a) = hub.active() else {
                hub.events_wake.notified().await;
                continue;
            };
            let on = |s: Signal| {
                if s == Signal::Remote {
                    hub.sync_soon();
                }
            };
            tokio::select! {
                stop = listen(&a.client, || cursor_of(&a.account), on) => {
                    tracing::info!(?stop, "SSE: подписка остановлена");
                    hub.events_wake.notified().await;
                }
                _ = hub.events_wake.notified() => {}
            }
        }
    });
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn install_id_is_created_once() {
        let tmp = tempfile::tempdir().unwrap();
        let a = install_id_in(&tmp.path().join("cfg")).unwrap();
        let b = install_id_in(&tmp.path().join("cfg")).unwrap();
        assert_eq!(a, b);
        assert_eq!(a.len(), 36);
    }

    #[test]
    fn without_account_require_says_not_signed_in() {
        let h = AccountHub::default();
        assert_eq!(h.require().err().as_deref(), Some("not_signed_in"));
    }
}
