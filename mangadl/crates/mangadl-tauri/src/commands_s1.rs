//! IPC S1 (спека §11, таблица «Формы IPC S1» в плане). Формы ответов —
//! `mangadl_sync::ipc`. Без входа всё, кроме `auth_*`, отвечает `not_signed_in`.
use std::sync::Arc;

use mangadl_account::{client, import_v2, Account, AccountError};
use mangadl_sync::ipc::*;
use mangadl_sync::{DeviceInfo, UserInfo};
use serde_json::{Map, Value};
use tauri::Emitter;

use crate::account_hub::{hub, server_url, Active, APP_VERSION};
use crate::session_store;

/// Ошибка для фронта: коды из `mangadl_sync::ipc`, остальное — текст сервера.
pub fn human(e: &AccountError) -> String {
    match e {
        AccountError::Server { status: 426, .. } => ERR_UPGRADE.into(),
        AccountError::Server { status: 401, .. } => ERR_SIGNED_OUT.into(),
        AccountError::Server { message, .. } => message.clone(),
        AccountError::Http(err) => {
            // Фронту — код «offline», в лог — настоящая причина (TLS, DNS, таймаут):
            // без неё «offline» на телефоне не отличить от реальной сети.
            tracing::warn!(error = ?err, "сетевая ошибка аккаунта");
            ERR_OFFLINE.into()
        }
        other => other.to_string(),
    }
}

fn err(e: AccountError) -> String {
    human(&e)
}

#[tauri::command]
pub fn set_output_root(output_root: String) {
    *hub().output_root.lock().unwrap_or_else(|p| p.into_inner()) = Some(output_root);
}

#[tauri::command]
pub fn auth_status() -> AuthStatus {
    let (server, source) = crate::account_hub::server_with_source();
    let Some(a) = hub().active() else {
        return AuthStatus {
            signed_in: false,
            user: None,
            nick: None,
            server,
            last_sync: None,
            pending: 0,
            email: None,
            server_source: source.into(),
            google_configured: google_configured(),
        };
    };
    let nick = a.account.meta_get("nick").ok().flatten();
    AuthStatus {
        signed_in: true,
        user: Some(UserInfo {
            id: a.user.id.clone(),
            nick: nick.clone(),
        }),
        nick,
        server: a.server.clone(),
        last_sync: a
            .account
            .meta_get("last_sync")
            .ok()
            .flatten()
            .and_then(|s| s.parse().ok()),
        pending: a.account.pending().unwrap_or(0),
        email: a.account.meta_get("email").ok().flatten(),
        server_source: source.into(),
        google_configured: google_configured(),
    }
}

#[cfg(desktop)]
fn google_configured() -> bool {
    crate::auth::OAuthClient::from_env().is_some()
}

#[cfg(not(desktop))]
fn google_configured() -> bool {
    web_client_id().is_some()
}

/// Как собрать релиз со входом — в лог (mangadl.log), не в окно.
const BUILD_HINT: &str = "релиз собирается scripts/release.ps1: он вшивает при сборке \
(option_env!) MANGADL_GOOGLE_CLIENT_ID/_SECRET, MANGADL_GOOGLE_WEB_CLIENT_ID (APK) и \
MANGADL_SERVER из ~/.mangadl-secrets; прямой cargo/tauri build без этих env даёт сборку \
без входа. Проверка: auth_status.google_configured=true и server_source=built";

/// Весь вход §7: браузер → loopback → id_token → сессия сервера. Ответ
/// сразу, итог — событие `auth://done`.
#[tauri::command]
pub fn auth_login(app: tauri::AppHandle) -> Result<(), String> {
    let (tx, rx) = tokio::sync::oneshot::channel();
    *hub().login_cancel.lock().unwrap_or_else(|p| p.into_inner()) = Some(tx);
    tauri::async_runtime::spawn(async move {
        let done = match login(&app, rx).await {
            Ok(needs_nick) => AuthDone {
                ok: true,
                error: None,
                needs_nick,
            },
            Err(e) => {
                tracing::warn!(error = %e, "вход через Google не удался");
                AuthDone {
                    ok: false,
                    error: Some(e),
                    needs_nick: false,
                }
            }
        };
        let _ = app.emit("auth://done", done);
    });
    Ok(())
}

/// ПК: системный браузер + loopback + PKCE (спека §7). `nonce` не нужен.
#[cfg(desktop)]
async fn google_id_token(
    app: &tauri::AppHandle,
    cancel: tokio::sync::oneshot::Receiver<()>,
) -> Result<(String, Option<String>), String> {
    use tauri_plugin_opener::OpenerExt;
    let Some(oauth) = crate::auth::OAuthClient::from_env() else {
        tracing::error!("нет MANGADL_GOOGLE_CLIENT_ID ни в env, ни в сборке; {BUILD_HINT}");
        return Err("сборка без MANGADL_GOOGLE_CLIENT_ID — вход через Google недоступен".into());
    };
    let open = |url: &str| {
        app.opener()
            .open_url(url, None::<&str>)
            .map_err(|e| format!("не удалось открыть браузер: {e}"))
    };
    let id_token = crate::auth::login_flow(&oauth, open, cancel).await?;
    Ok((id_token, None))
}

/// Web client ID для входа на телефоне: env процесса, иначе вшитый при сборке.
#[cfg(not(desktop))]
fn web_client_id() -> Option<String> {
    std::env::var("MANGADL_GOOGLE_WEB_CLIENT_ID")
        .ok()
        .or_else(|| option_env!("MANGADL_GOOGLE_WEB_CLIENT_ID").map(String::from))
        .filter(|v| !v.is_empty())
}

/// Android: Credential Manager (плагин S5). `aud` id_token = Web client ID,
/// сервер сверяет `nonce` (спека §16, S5).
#[cfg(not(desktop))]
async fn google_id_token(
    app: &tauri::AppHandle,
    _cancel: tokio::sync::oneshot::Receiver<()>,
) -> Result<(String, Option<String>), String> {
    use base64::Engine;
    let Some(web) = web_client_id() else {
        tracing::error!("нет MANGADL_GOOGLE_WEB_CLIENT_ID ни в env, ни в сборке; {BUILD_HINT}");
        return Err("вход на телефоне ещё не настроен (нет Web client ID)".into());
    };
    let nonce = base64::engine::general_purpose::URL_SAFE_NO_PAD.encode(rand::random::<[u8; 16]>());
    let (app, n) = (app.clone(), nonce.clone());
    // google_sign_in блокирует поток до выбора аккаунта.
    let id_token = tauri::async_runtime::spawn_blocking(move || {
        tauri_plugin_mangadl_mobile::google_sign_in(&app, &web, Some(&n))
    })
    .await
    .map_err(|e| e.to_string())??;
    Ok((id_token, Some(nonce)))
}

fn hostname() -> String {
    std::env::var("COMPUTERNAME")
        .or_else(|_| std::env::var("HOSTNAME"))
        .unwrap_or_else(|_| {
            if cfg!(desktop) {
                "ПК"
            } else {
                "Телефон"
            }
            .into()
        })
}

async fn login(
    app: &tauri::AppHandle,
    cancel: tokio::sync::oneshot::Receiver<()>,
) -> Result<bool, String> {
    let (id_token, nonce) = google_id_token(app, cancel).await?;
    let server = server_url();
    let device = DeviceInfo {
        name: hostname(),
        platform: std::env::consts::OS.into(),
        install_id: hub().install_id(),
    };
    let resp = client::login_google(&server, APP_VERSION, &id_token, device, nonce.as_deref())
        .await
        .map_err(err)?;
    let needs_nick = activate(
        &server,
        &resp.user.id,
        &resp.device_id,
        &resp.session,
        resp.user.nick,
    )?;
    // Email — сразу, чтобы auth_status показал его уже после auth://done.
    if let Some(a) = hub().active() {
        if let Ok(me) = a.client.me().await {
            let _ = a.account.meta_set("email", &me.email);
        }
    }
    Ok(needs_nick)
}

/// Заводит папку аккаунта, сессию и делает аккаунт активным. Общий путь
/// для Google-входа и dev-входа стенда. Возвращает «нужен ник».
pub fn activate(
    server: &str,
    user_id: &str,
    device_id: &str,
    session: &str,
    nick: Option<String>,
) -> Result<bool, String> {
    let base = hub().accounts_dir().ok_or("нет папки данных приложения")?;
    let dir = base.join(user_id);
    std::fs::create_dir_all(&dir).map_err(|e| e.to_string())?;
    std::fs::write(dir.join("device_id"), device_id).map_err(|e| e.to_string())?;
    let last = serde_json::json!({"user_id": user_id, "server": server});
    std::fs::write(base.join("last.json"), last.to_string()).map_err(|e| e.to_string())?;
    session_store::save(server, user_id, session)?;
    let account = Account::open(&dir, device_id).map_err(err)?;
    if let Some(n) = &nick {
        account.meta_set("nick", n).map_err(err)?;
    }
    let needs_nick = nick.is_none();
    hub().set(Some(Arc::new(Active {
        client: client::SyncClient::new(server, session, APP_VERSION),
        account,
        user: UserInfo {
            id: user_id.into(),
            nick,
        },
        server: server.into(),
    })));
    Ok(needs_nick)
}

#[tauri::command]
pub fn auth_cancel() {
    let tx = hub()
        .login_cancel
        .lock()
        .unwrap_or_else(|p| p.into_inner())
        .take();
    if let Some(tx) = tx {
        let _ = tx.send(());
    }
}

/// Выход (D6): последний синк, если есть что отправить; без сети и без
/// `force` — ошибка `unsynced:<N>` (фронт спрашивает и повторяет с force).
/// Удаляет сессию и папку аккаунта; `Library/` не трогается.
#[tauri::command]
pub async fn auth_logout(force: bool) -> Result<(), String> {
    let a = hub().require()?;
    let pending = a.account.pending().unwrap_or(0);
    if pending > 0 && a.client.sync(&a.account).await.is_err() && !force {
        return Err(format!("{ERR_UNSYNCED_PREFIX}{pending}"));
    }
    let _ = a.client.logout().await;
    session_store::clear(&a.server, &a.user.id);
    hub().set(None);
    if let Some(base) = hub().accounts_dir() {
        let _ = std::fs::remove_file(base.join("last.json"));
    }
    let dir = a.account.dir().to_path_buf();
    drop(a); // закрыть БД до удаления папки: Windows держит открытый файл
             // БД может ещё держать идущий синк (свой Arc<Active>) — ждём, пока отпустит.
             // Сессия уже стёрта: сбой уборки не делает выход ошибкой, иначе фронт
             // оставался в Настройках, а повторный «Выйти» отвечал not_signed_in.
    for attempt in 1..=10 {
        match std::fs::remove_dir_all(&dir) {
            Ok(()) => break,
            Err(e) if attempt == 10 => {
                tracing::warn!(error = %e, "папка аккаунта не удалена при выходе")
            }
            Err(_) => tokio::time::sleep(std::time::Duration::from_millis(300)).await,
        }
    }
    Ok(())
}

#[tauri::command]
pub async fn set_nick(nick: String) -> Result<String, String> {
    let a = hub().require()?;
    let n = a.client.set_nick(&nick).await.map_err(err)?;
    a.account.meta_set("nick", &n).map_err(err)?;
    Ok(n)
}

#[tauri::command]
pub fn sync_now() -> Result<(), String> {
    hub().require()?;
    hub().sync_soon();
    Ok(())
}

/// tokens.json v2: `config_dir()` ядра уже учитывает MANGADL_HOME.
fn v2_tokens_path() -> std::path::PathBuf {
    mangadl_core::tokens::config_dir()
        .map(|d| d.join("tokens.json"))
        .unwrap_or_default()
}

#[tauri::command]
pub fn import_v2_scan(output_root: String, settings: Option<Value>) -> V2Summary {
    let lib = mangadl_core::Library::new(&output_root);
    import_v2::scan(&lib, &v2_tokens_path(), settings.as_ref())
}

#[tauri::command]
pub fn import_v2_apply(output_root: String, settings: Option<Value>) -> Result<V2Summary, String> {
    let a = hub().require()?;
    let lib = mangadl_core::Library::new(&output_root);
    let s =
        import_v2::apply(&a.account, &lib, &v2_tokens_path(), settings.as_ref()).map_err(err)?;
    hub().kick();
    Ok(s)
}

/// Кнопка «Импорт из v2»: старый файл экспорта `mangadl-state.json`.
#[cfg(desktop)]
#[tauri::command]
pub async fn import_v2_file(
    app: tauri::AppHandle,
    output_root: String,
) -> Result<Option<V2Summary>, String> {
    use tauri_plugin_dialog::DialogExt;
    let a = hub().require()?;
    let picked = tauri::async_runtime::spawn_blocking(move || {
        app.dialog()
            .file()
            .add_filter("JSON", &["json"])
            .blocking_pick_file()
            .and_then(|p| p.into_path().ok())
    })
    .await
    .map_err(|e| e.to_string())?;
    let Some(path) = picked else {
        return Ok(None);
    };
    let bytes = std::fs::read(&path).map_err(|e| format!("чтение файла: {e}"))?;
    let file: mangadl_core::library::ExportFile =
        serde_json::from_slice(&bytes).map_err(|e| format!("это не файл экспорта MangaDL: {e}"))?;
    let lib = mangadl_core::Library::new(&output_root);
    let s = import_v2::apply_export_file(&a.account, &lib, &file).map_err(err)?;
    hub().kick();
    Ok(Some(s))
}

#[cfg(not(desktop))]
#[tauri::command]
pub async fn import_v2_file(_output_root: String) -> Result<Option<V2Summary>, String> {
    Err("импорт файла экспорта доступен только на ПК".into())
}

#[tauri::command]
pub fn history_push(kind: HistoryKind, key: String, value: Value) -> Result<(), String> {
    let a = hub().require()?;
    a.account.history_push(kind, &key, value).map_err(err)?;
    hub().kick();
    Ok(())
}

#[tauri::command]
pub fn history_list(kind: HistoryKind) -> Result<Vec<HistoryItem>, String> {
    hub().require()?.account.history_list(kind).map_err(err)
}

#[tauri::command]
pub fn settings_get() -> Result<Map<String, Value>, String> {
    hub().require()?.account.settings_get().map_err(err)
}

#[tauri::command]
pub fn settings_patch(patch: Map<String, Value>) -> Result<Map<String, Value>, String> {
    let a = hub().require()?;
    let out = a.account.settings_patch(&patch).map_err(err)?;
    hub().kick();
    Ok(out)
}

/// Проверка ника на лету (онбординг): правила — локально, занятость — сервер.
/// Без сети — `available: false` и `error: "offline"`.
#[tauri::command]
pub async fn nick_check(nick: String) -> Result<NickCheck, String> {
    let a = hub().require()?;
    if !mangadl_sync::valid_nick(nick.trim()) {
        return Ok(NickCheck {
            available: false,
            error: Some(mangadl_sync::NICK_RULES.into()),
        });
    }
    match a.client.nick_available(nick.trim()).await {
        Ok(r) => Ok(NickCheck {
            available: r.available,
            error: (!r.available).then(|| "этот ник уже занят".into()),
        }),
        Err(e) => Ok(NickCheck {
            available: false,
            error: Some(human(&e)),
        }),
    }
}

/// «×» у недавнего запроса / «недавно смотрел» (D18).
#[tauri::command]
pub fn history_remove(kind: HistoryKind, key: Option<String>) -> Result<(), String> {
    let a = hub().require()?;
    // Без key — «Очистить» (так зовёт фронт S2); то же, что history_clear.
    match key {
        Some(k) => a.account.history_remove(kind, &k).map_err(err)?,
        None => {
            a.account.history_clear(kind).map_err(err)?;
        }
    }
    hub().kick();
    Ok(())
}

/// «Очистить» историю вида; возвращает число удалённых.
#[tauri::command]
pub fn history_clear(kind: HistoryKind) -> Result<usize, String> {
    let a = hub().require()?;
    let n = a.account.history_clear(kind).map_err(err)?;
    hub().kick();
    Ok(n)
}

/// Экран входов (D43): для каждого сайта реестра — откуда токен
/// (`personal` / `master` / `none`). Без входа — по tokens.json v2.
#[tauri::command]
pub fn token_sources() -> Vec<TokenSource> {
    crate::account_hub::token_sources()
}

// ---------- Тайтлы без папки на этом ПК (D60) ----------

/// Состояние тайтла по uid (та же проекция, что `state_get`) + метаданные
/// из аккаунта: экран тайтла, скачанного только на другом устройстве.
#[tauri::command]
pub fn state_by_uid(uid: String) -> Result<UidState, String> {
    hub().require()?.account.state_by_uid(&uid).map_err(err)
}

/// Тайтлы аккаунта, у которых нет папки в `outputRoot/Library` этого ПК.
#[tauri::command]
pub fn titles_without_dir(output_root: String) -> Result<Vec<RemoteTitle>, String> {
    let a = hub().require()?;
    let lib = mangadl_core::Library::new(&output_root);
    a.account
        .titles_without(&mangadl_account::remote::local_uids(&lib))
        .map_err(err)
}

/// `state_patch` по uid — для тайтла без папки (прогресс, закладки, отслеживание).
#[tauri::command]
pub fn state_patch_uid(
    uid: String,
    patch: mangadl_core::TitleState,
) -> Result<mangadl_core::TitleState, String> {
    let a = hub().require()?;
    let st = a.account.patch_state(&uid, &patch).map_err(err)?;
    hub().kick();
    Ok(st)
}

/// «Убрать из Моё»: tombstones записи `title` и состояния тайтла по uid
/// (прогресс, закладки, отслеживание…) + «Недавно смотрел»; синк разнесёт
/// удаление по всем устройствам. Папку на диске не трогает.
#[tauri::command]
pub fn title_forget(uid: String) -> Result<(), String> {
    let a = hub().require()?;
    a.account.forget_title(&uid).map_err(err)?;
    hub().kick();
    Ok(())
}

/// `remove_bookmark` по uid (tombstone).
#[tauri::command]
pub fn remove_bookmark_uid(uid: String, key: String) -> Result<mangadl_core::TitleState, String> {
    let a = hub().require()?;
    let st = a.account.remove_bookmark(&uid, &key).map_err(err)?;
    hub().kick();
    Ok(st)
}
