//! Захват Bearer-токена из вебвью логина (Фаза 6, ARCHITECTURE §7, решение D3).
//!
//! Один путь (D3): открыть страницу логина источника во встроенном вебвью;
//! инъектированный скрипт опрашивает `localStorage`/`sessionStorage`/cookie на
//! `eyJ…`-JWT и зовёт команду `token_found`. Перехват HTTP-заголовков НЕ делаем
//! (лишняя платформенная сложность; тот же JS-путь работает и на Android).
//! Найденный токен → `tokens.json` (тот же файл, что у Python `token_window`),
//! агрегатор подхватывает его при следующем запросе. Только dev-инструмент
//! (за фичей `devtools`); в проде — мастер-аккаунты через ручную вставку/ENV.

use std::sync::Mutex;

use mangadl_core::tokens;
use tauri::{Emitter, Manager, WebviewUrl, WebviewWindowBuilder};

/// Стартовые страницы логина по источникам — порт `LOGIN_URLS` (token_window.py).
pub const LOGIN_URLS: &[(&str, &str)] = &[
    ("mangalib", "https://mangalib.me/ru"),
    ("yaoilib", "https://v2.slashlib.me/ru"),
    ("hentailib", "https://hentailib.me/ru"),
    ("ranobelib", "https://ranobelib.me/ru"),
    ("animelib", "https://anilib.me/ru"),
    ("remanga", "https://remanga.org/"),
    ("senkuro", "https://senkuro.com/"),
    ("inkstory", "https://inkstory.net/"),
    ("mangahub", "https://mangahub.ru/"),
    ("mangadex", "https://mangadex.org/"),
];

/// Метка единственного окна логина (одна активная вкладка на приложение).
const LOGIN_LABEL: &str = "login";

/// Для какого источника сейчас открыт логин. Скрипт-опросчик источник не знает —
/// он лишь находит токен; принадлежность решаем здесь (окно переиспользуется).
static CURRENT_SOURCE: Mutex<String> = Mutex::new(String::new());

/// JS-опросчик хранилища: ищет `eyJ…`-JWT в localStorage/sessionStorage/cookie
/// и зовёт `token_found`. Источник-агностичный (принадлежность — на стороне Rust).
const CAPTURE_SCRIPT: &str = r#"
(function () {
  var re = /eyJ[A-Za-z0-9._-]{20,}/;
  function scan() {
    try {
      var bags = [window.localStorage, window.sessionStorage];
      for (var i = 0; i < bags.length; i++) {
        var m = JSON.stringify(Object.assign({}, bags[i])).match(re);
        if (m) return m[0];
      }
      var c = (document.cookie || "").match(re);
      if (c) return c[0];
    } catch (e) {}
    return null;
  }
  var sent = "";
  setInterval(function () {
    var t = scan();
    if (!t || t === sent) return;
    var inv = window.__TAURI__ && window.__TAURI__.core && window.__TAURI__.core.invoke;
    if (inv) { sent = t; inv("token_found", { token: "Bearer " + t }); }
  }, 1500);
})();
"#;

fn login_url(source_id: &str) -> Option<&'static str> {
    LOGIN_URLS
        .iter()
        .find(|(id, _)| *id == source_id)
        .map(|(_, u)| *u)
}

/// Источники с доступным захватом из вебвью (фронт рисует по ним кнопки).
#[tauri::command]
pub fn login_sources() -> Vec<String> {
    LOGIN_URLS.iter().map(|(id, _)| (*id).to_string()).collect()
}

/// Открыть (или переиспользовать) окно логина источника.
#[tauri::command]
pub async fn open_login(app: tauri::AppHandle, source_id: String) -> Result<(), String> {
    let url =
        login_url(&source_id).ok_or_else(|| format!("нет страницы логина для {source_id}"))?;
    let parsed: tauri::Url = url.parse().map_err(|e| format!("плохой URL логина: {e}"))?;
    *CURRENT_SOURCE.lock().expect("mutex не отравлен") = source_id.clone();

    // Одна активная вкладка: если окно уже есть — просто ведём его на новый сайт
    // (инъектированный скрипт перезапускается на каждой загрузке страницы).
    if let Some(w) = app.get_webview_window(LOGIN_LABEL) {
        w.navigate(parsed).map_err(|e| e.to_string())?;
        let _ = w.set_focus();
        return Ok(());
    }
    WebviewWindowBuilder::new(&app, LOGIN_LABEL, WebviewUrl::External(parsed))
        .title(format!("Вход: {source_id} — захват токена (dev)"))
        .inner_size(1100.0, 820.0)
        .initialization_script(CAPTURE_SCRIPT)
        .build()
        .map_err(|e| e.to_string())?;
    Ok(())
}

/// Зовётся инъектированным скриптом при находке токена: сохраняет и сообщает UI.
#[tauri::command]
pub fn token_found(app: tauri::AppHandle, token: String) -> Result<(), String> {
    let source_id = CURRENT_SOURCE.lock().expect("mutex не отравлен").clone();
    if source_id.is_empty() {
        return Ok(()); // окно логина ещё не открывали — игнор
    }
    tokens::save_token(&source_id, &token).map_err(|e| e.to_string())?;
    // Основной UI (Settings) обновит список сохранённых токенов.
    let _ = app.emit("token://captured", &source_id);
    Ok(())
}
