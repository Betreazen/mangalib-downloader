//! IPC и фон S4 поверх `mangadl_account::devices` (спека §3–§6, §10):
//! устройства, инвентарь, правила автоскачки, удалённые команды. Логика —
//! в mangadl-account (её же зовёт device-sim), здесь обёртки и события.
use std::collections::{BTreeMap, HashMap, HashSet};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{LazyLock, Mutex};
use std::time::{Duration, Instant};

use mangadl_account::devices::*;
use mangadl_account::AccountError;
use mangadl_core::inventory::AutoMode;
use mangadl_core::remote::{CommandState, CommandStatus, RemoteCommand, Select};
use mangadl_core::Library;
use mangadl_sync::{DeviceRow, Kind};
use serde::{Deserialize, Serialize};
use tauri::{AppHandle, Emitter, Listener};

use crate::account_hub::hub;

/// Публикация в фоне (из library_list / download_chapters): без входа — ничего.
pub fn publish_soon(output_root: &str, only: Option<String>) {
    let Some(a) = hub().active() else { return };
    let lib = Library::new(output_root);
    tauri::async_runtime::spawn_blocking(move || {
        match publish(&a.account, &lib, only.as_deref()) {
            Ok(0) => {}
            Ok(_) => hub().kick(),
            Err(e) => tracing::warn!(error = %e, "инвентарь не опубликован"),
        }
    });
}

// ---------- фон: после каждого синка ----------

/// Уже отданные фронту команды в этом запуске (Resume после рестарта — снова).
static EMITTED: LazyLock<Mutex<HashSet<String>>> = LazyLock::new(Default::default);
/// Последний список устройств — подписи «с телефона» офлайн.
static DEVICES: LazyLock<Mutex<Vec<DeviceRow>>> = LazyLock::new(Default::default);

// Подпись устройства для уведомления отправителю (ПК и телефон, S5 § 7).
fn device_name(id: &str) -> String {
    DEVICES
        .lock()
        .unwrap_or_else(|e| e.into_inner())
        .iter()
        .find(|d| d.id == id)
        .map_or_else(|| "Другое устройство".into(), |d| d.name.clone())
}

fn known_source(id: &str) -> bool {
    mangadl_core::registry::source_meta()
        .iter()
        .any(|m| m.id == id)
}

fn after_sync(app: &AppHandle) {
    let Some(a) = hub().active() else { return };
    match process(&a.account, &known_source) {
        Ok(outs) => {
            for o in outs {
                match o {
                    Out::Queue(inc) => {
                        let fresh = EMITTED
                            .lock()
                            .unwrap_or_else(|e| e.into_inner())
                            .insert(inc.id.clone());
                        if fresh {
                            let _ = app.emit("remote://command", &inc);
                        }
                    }
                    Out::Cancel(id) => {
                        let _ = app.emit("remote://cancel", serde_json::json!({ "id": id }));
                    }
                }
            }
            // Пинать синк, только если разбор что-то записал (статусы команд):
            // безусловный kick после каждого sync://done давал петлю «синк раз
            // в ~2 с» — тосты «Синхронизировано» стопкой и шторм запросов (D65).
            if a.account.pending().unwrap_or(0) > 0 {
                hub().kick();
            }
        }
        Err(e) => tracing::warn!(error = %e, "удалённые команды не разобраны"),
    }
    match finished_unseen(&a.account) {
        Ok(list) => {
            for s in list {
                let _ = app.emit("remote://state", &s);
                notify_finished(app, &s);
            }
        }
        Err(e) => tracing::warn!(error = %e, "статусы команд не прочитаны"),
    }
}

fn notify_finished(app: &AppHandle, s: &Sent) {
    let who = device_name(&s.command.target);
    let body = match &s.status {
        Some(st) if st.state == CommandState::Done => {
            format!("«{}» · {} гл.", s.command.title, st.done.unwrap_or(0))
        }
        Some(st) => format!(
            "«{}»: {}",
            s.command.title,
            st.error.as_deref().unwrap_or("не удалось")
        ),
        None => return,
    };
    crate::notify::show(
        app,
        &crate::notify::Note {
            title: format!("{who}: скачивание по вашей команде"),
            body,
            route: Some(format!("title:{}", s.command.uid)),
        },
    );
}

/// Подписка на итог каждого прохода синка (событие S1 `sync://done`).
pub fn init(app: &AppHandle) {
    let h = app.clone();
    app.listen_any("sync://done", move |_| {
        let h = h.clone();
        tauri::async_runtime::spawn_blocking(move || after_sync(&h));
    });
}

// ---------- IPC ----------

fn active() -> Result<std::sync::Arc<crate::account_hub::Active>, String> {
    hub().require()
}

fn e(e: AccountError) -> String {
    crate::commands_s1::human(&e)
}

#[derive(Clone, Debug, Serialize)]
pub struct DeviceView {
    #[serde(flatten)]
    pub row: DeviceRow,
    pub this_device: bool,
    /// Глав на устройстве по записям `inventory`.
    pub chapters: usize,
}

/// Сколько живёт ответ сервера со списком устройств (D65: фронт звал его на
/// каждый синк, а это ~раз в 2 с во время скачки → 429 у всего остального).
const DEVICES_TTL: Duration = Duration::from_secs(60);
/// Когда последний раз ходили на сервер за списком; `None` — не ходили или
/// сброшено (revoke).
static FETCHED: Mutex<Option<Instant>> = Mutex::new(None);
/// Эпизод 429 уже в логе — молчим до первого удачного ответа.
static LIMITED: AtomicBool = AtomicBool::new(false);

/// Ответ ещё свежий — в сеть не ходим.
fn fresh(at: Option<Instant>, now: Instant) -> bool {
    at.is_some_and(|t| now.saturating_duration_since(t) < DEVICES_TTL)
}

/// Сходить на сервер за списком, если кэш устарел. Ошибка тоже «сбрасывает
/// таймер»: и при 429, и без сети повтор — не раньше чем через TTL.
async fn refresh_devices(a: &crate::account_hub::Active) {
    let now = Instant::now();
    {
        let mut at = FETCHED.lock().unwrap_or_else(|p| p.into_inner());
        if fresh(*at, now) {
            return;
        }
        *at = Some(now);
    }
    match a.client.devices().await {
        Ok(rows) => {
            *DEVICES.lock().unwrap_or_else(|p| p.into_inner()) = rows;
            LIMITED.store(false, Ordering::Relaxed);
        }
        Err(AccountError::Server { status: 429, .. }) => {
            if !LIMITED.swap(true, Ordering::Relaxed) {
                tracing::warn!("лимит запросов сервера: список устройств из кэша");
            }
        }
        Err(err) => tracing::warn!(error = %err, "список устройств из кэша"),
    }
}

/// Мои устройства: сервер не чаще раза в минуту, иначе и без сети — последний
/// известный список.
#[tauri::command]
pub async fn devices_list() -> Result<Vec<DeviceView>, String> {
    let a = active()?;
    refresh_devices(&a).await;
    let me = a.account.device_id().to_string();
    let mut chapters: HashMap<String, usize> = HashMap::new();
    for list in inventory_map(&a.account).map_err(e)?.values() {
        for en in list {
            *chapters.entry(en.device_id.clone()).or_default() += en.count;
        }
    }
    let rows = DEVICES.lock().unwrap_or_else(|p| p.into_inner()).clone();
    Ok(rows
        .into_iter()
        .map(|row| DeviceView {
            this_device: row.id == me,
            chapters: chapters.get(&row.id).copied().unwrap_or(0),
            row,
        })
        .collect())
}

/// «Выйти на нём» для другого устройства (своё — через `auth_logout`).
#[tauri::command]
pub async fn device_revoke(id: String) -> Result<(), String> {
    let a = active()?;
    a.client.revoke_device(&id).await.map_err(e)?;
    // Следующий devices_list — сразу с сервера: «Выйти на нём» должно быть видно.
    *FETCHED.lock().unwrap_or_else(|p| p.into_inner()) = None;
    hub().sync_soon();
    Ok(())
}

#[tauri::command]
pub fn inventory_all() -> Result<BTreeMap<String, Vec<InvEntry>>, String> {
    inventory_map(&active()?.account).map_err(e)
}

#[tauri::command]
pub fn inventory_title(uid: String) -> Result<Vec<InvDetail>, String> {
    inventory_of(&active()?.account, &uid).map_err(e)
}

#[tauri::command]
pub fn autodl_rule_get() -> Result<AutoMode, String> {
    rule(&active()?.account).map_err(e)
}

#[tauri::command]
pub fn autodl_rule_set(mode: AutoMode) -> Result<(), String> {
    let a = active()?;
    let me = a.account.device_id().to_string();
    a.account
        .put_local(
            Kind::AutodlRule,
            "",
            &me,
            Some(to_value(&RuleValue { mode })),
        )
        .map_err(e)?;
    hub().kick();
    Ok(())
}

/// Галочка «качать новые на этом устройстве»: `null` — по умолчанию (§6).
#[tauri::command]
pub fn autodl_title_get(uid: String) -> Result<Option<bool>, String> {
    title_flag(&active()?.account, &uid).map_err(e)
}

#[tauri::command]
pub fn autodl_title_set(uid: String, on: Option<bool>) -> Result<(), String> {
    let a = active()?;
    let me = a.account.device_id().to_string();
    let v = on.map(|on| to_value(&FlagValue { on }));
    a.account.put_local(Kind::Autodl, &uid, &me, v).map_err(e)?;
    hub().kick();
    Ok(())
}

/// Задание с фронта: тайтл и выбор глав, без устройств и времени.
#[derive(Clone, Debug, Deserialize)]
pub struct Job {
    pub uid: String,
    pub title: String,
    #[serde(default)]
    pub cover_url: String,
    pub source_id: String,
    pub manga_id: String,
    #[serde(default)]
    pub branch_id: Option<String>,
    pub select: Select,
}

/// «Скачать на другом устройстве» → id команды.
#[tauri::command]
pub fn remote_download(target: String, job: Job) -> Result<String, String> {
    let a = active()?;
    let cmd = RemoteCommand {
        target,
        from: a.account.device_id().into(),
        uid: job.uid,
        title: job.title,
        cover_url: job.cover_url,
        source_id: job.source_id,
        manga_id: job.manga_id,
        branch_id: job.branch_id,
        select: job.select,
        created_at: a.account.now_ms(),
    };
    let id = uuid::Uuid::now_v7().to_string();
    a.account
        .put_local(Kind::Command, "", &id, Some(to_value(&cmd)))
        .map_err(e)?;
    hub().kick();
    Ok(id)
}

#[tauri::command]
pub fn remote_commands_sent(uid: Option<String>) -> Result<Vec<Sent>, String> {
    sent(&active()?.account, uid.as_deref()).map_err(e)
}

/// Отмена своей команды (tombstone): получатель уберёт её, если не начал.
#[tauri::command]
pub fn remote_command_cancel(id: String) -> Result<(), String> {
    let a = active()?;
    a.account
        .put_local(Kind::Command, "", &id, None)
        .map_err(e)?;
    hub().kick();
    Ok(())
}

/// Принятые этим устройством и не законченные — фронт берёт при монтировании.
#[tauri::command]
pub fn remote_commands_pending() -> Result<Vec<Incoming>, String> {
    pending(&active()?.account).map_err(e)
}

/// Итог задания от фронта: `done` / `failed` / `cancelled` (+ счётчики).
#[derive(Clone, Debug, Deserialize)]
pub struct Report {
    pub state: CommandState,
    #[serde(default)]
    pub done: Option<usize>,
    #[serde(default)]
    pub failed: Option<usize>,
    #[serde(default)]
    pub locked: Option<usize>,
    #[serde(default)]
    pub error: Option<String>,
}

#[tauri::command]
pub fn remote_command_report(id: String, report: Report) -> Result<(), String> {
    let a = active()?;
    let st = CommandStatus {
        state: report.state,
        done: report.done,
        failed: report.failed,
        locked: report.locked,
        error: report.error,
        at: a.account.now_ms(),
    };
    a.account
        .put_local(Kind::CommandState, "", &id, Some(to_value(&st)))
        .map_err(e)?;
    hub().kick();
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn devices_cache_lives_ttl() {
        let t = Instant::now();
        assert!(!fresh(None, t), "не ходили — идём на сервер");
        assert!(fresh(Some(t), t));
        assert!(
            fresh(Some(t), t + Duration::from_secs(59)),
            "в пределах TTL — кэш"
        );
        assert!(!fresh(Some(t), t + DEVICES_TTL), "TTL вышел — снова сервер");
    }
}
