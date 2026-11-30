//! Захват Bearer-токена из вебвью логина (решение D3: webview + чтение хранилища).
//!
//! Один путь (D3): открыть страницу логина источника во встроенном вебвью;
//! инъектированный скрипт опрашивает `localStorage`/`sessionStorage`/cookie на
//! `eyJ…`-JWT и зовёт команду `token_found`. Перехват HTTP-заголовков НЕ делаем
//! (лишняя платформенная сложность; тот же JS-путь работает и на Android).
//! Найденный токен → `tokens.json` (тот же файл, что у Python `token_window`),
//! агрегатор подхватывает его при следующем запросе. Только dev-инструмент
//! (за фичей `devtools`); в проде — мастер-аккаунты через ручную вставку/ENV.

use std::sync::Mutex;

use tauri::{Emitter, Manager, WebviewUrl, WebviewWindowBuilder};

/// Стартовые страницы логина по источникам. Покрывают ВЕСЬ реестр — логин
/// доступен везде; захват универсален (JWT/cookie-токен, см.
/// ниже), а для сессионных сайтов диагностика подсказывает нужную куку.
pub const LOGIN_URLS: &[(&str, &str)] = &[
    ("mangalib", "https://mangalib.me/ru"),
    ("yaoilib", "https://v2.slashlib.me/ru"),
    ("hentailib", "https://hentailib.me/ru"),
    ("remanga", "https://remanga.org/"),
    ("senkuro", "https://senkuro.com/"),
    ("inkstory", "https://inkstory.net/"),
    ("mangahub", "https://mangahub.ru/"),
    ("mangadex", "https://mangadex.org/"),
    // Рабочее зеркало ReadManga — `a.zazaza.me` (siteId=1 в SSO GroupLe);
    // `readmanga.ru` → `1.readmanga.club` (siteId=13) отвечает NOT FOUND на всё,
    // кроме входа, — SSO вело на мёртвый сайт. `/internal/auth` → вход GroupLe
    // → `continueSso` обратно на зеркало (см. docs/SITES.md).
    ("readmanga", "https://a.zazaza.me/internal/auth"),
    ("mangabuff", "https://mangabuff.ru/"),
    ("mangapoisk", "https://mangapoisk.live/"),
    ("comx", "https://com-x.life/"),
    ("webtoons", "https://www.webtoons.com/"),
];

/// Источники, чей bearer-токен лежит в **куке** (не JWT в localStorage) — их
/// `document.cookie`-скрипт не ловит (не `eyJ…`, часто на другом поддомене).
/// Формат: (id источника, имя куки с токеном, подстрока домена куки). Значение
/// куки сохраняем как Bearer — адаптеры этих сайтов уже шлют `Authorization`.
/// Выяснено диагностикой окна логина (`window.cookies()`). ReManga с 2026-11
/// держит токен в куке `auth:token` (фронт шлёт её как `Bearer`); старая кука
/// `token` — не вход, с ней `users/current` отвечает 401.
const COOKIE_TOKEN_SOURCES: &[(&str, &str, &str)] = &[
    ("remanga", "auth:token", "remanga.org"),
    ("senkuro", "access_token", "senkuro"),
];

/// Сессионные сайты (вход = cookie-jar), чьи куки окна входа опрашиваем по
/// таймеру. Конец входа на зеркале ReadManga приходит без новой загрузки
/// страницы (JS/XHR, тост «Вход произведен»), а HttpOnly-куки сессии в
/// `document.cookie` не видны — JS-инвентарь не меняется и захват по нему
/// не срабатывал. Таймер читает `cookies()` окна напрямую.
const SESSION_POLL_SOURCES: &[&str] = &["readmanga", "comx"];

/// Шаг опроса кук окна входа.
const COOKIE_POLL_EVERY: std::time::Duration = std::time::Duration::from_millis(1500);

/// Поколение опроса: новое открытие окна гасит прежний цикл.
static POLL_GEN: std::sync::atomic::AtomicU64 = std::sync::atomic::AtomicU64::new(0);

/// Опрашивать ли куки окна входа этого сайта по таймеру.
fn polls_cookies(source_id: &str) -> bool {
    SESSION_POLL_SOURCES.contains(&source_id)
        || COOKIE_TOKEN_SOURCES
            .iter()
            .any(|(id, _, _)| *id == source_id)
}

/// Сайты, чей вход идёт через общий SSO-домен: (id источника, метка домена SSO).
/// Сессия SSO-домена зеркалу не годится — нужна кука самого зеркала, которую
/// оно ставит в конце SSO.
const SSO_HOSTS: &[(&str, &str)] = &[("readmanga", "grouple")];

/// Пути SSO-домена, где вход ещё идёт (форма, `continueSso`, OAuth) — тут ждём.
const SSO_AUTH_PATHS: &[&str] = &["/internal/auth", "/login", "/oauth2"];

/// Метка единственного окна логина (одна активная вкладка на приложение).
const LOGIN_LABEL: &str = "login";

/// Метка дочернего попапа соцлогина (`window.open` при входе через Google и т.п.).
const LOGIN_POPUP_LABEL: &str = "login-popup";

/// Для какого источника сейчас открыт логин. Скрипт-опросчик источник не знает —
/// он лишь находит токен; принадлежность решаем здесь (окно переиспользуется).
static CURRENT_SOURCE: Mutex<String> = Mutex::new(String::new());

/// Источники, для которых сессионный cookie-jar уже захвачен в это открытие окна.
/// Сессии Rails/PHP ротируются каждые ~1.5с — без гарда сохраняли бы на каждый
/// тик. Сбрасывается в `open_login` (переоткрытие = свежий захват).
static SESSION_CAPTURED: Mutex<Vec<String>> = Mutex::new(Vec::new());

/// Окно уже уводили с SSO-домена обратно на вход зеркала (раз на открытие окна:
/// если SSO сломано, не гоняем окно по кругу). Сброс — в `open_login`.
static SSO_RESUMED: Mutex<bool> = Mutex::new(false);

/// JS-опросчик хранилища: ищет `eyJ…`-JWT в localStorage/sessionStorage/cookie
/// и зовёт `token_found`. Источник-агностичный (принадлежность — на стороне Rust).
const CAPTURE_SCRIPT: &str = r#"
(function () {
  // Именно JWT-структура (header.payload.signature — две точки), а не любой
  // base64 c "eyJ": иначе ловим зашифрованные Laravel-куки (eyJpdiI6…={"iv":…),
  // которые не токены и ротируются (ложняк mangabuff).
  var JWT = /eyJ[A-Za-z0-9_-]{10,}\.[A-Za-z0-9_-]{10,}\.[A-Za-z0-9_-]{5,}/g;
  function scan() {
    try {
      var all = [];
      var bags = [window.localStorage, window.sessionStorage];
      for (var i = 0; i < bags.length; i++) {
        var s = JSON.stringify(Object.assign({}, bags[i]));
        var m;
        JWT.lastIndex = 0;
        while ((m = JWT.exec(s))) all.push(m[0]);
      }
      JWT.lastIndex = 0;
      var ck = (document.cookie || "").match(JWT);
      if (ck) all = all.concat(ck);
      if (!all.length) return null;
      // Самый длинный JWT — обычно access-токен. Детерминированно (иначе порядок
      // в stringify «прыгает» между токенами и токен пересохраняется зря).
      all.sort(function (a, b) { return b.length - a.length; });
      return all[0];
    } catch (e) {}
    return null;
  }
  function keys(bag) { try { return Object.keys(bag); } catch (e) { return []; } }
  function inventory() {
    var ck = [];
    try {
      ck = (document.cookie || "").split(";")
        .map(function (s) { return s.split("=")[0].trim(); })
        .filter(Boolean);
    } catch (e) {}
    return { ls: keys(window.localStorage), ss: keys(window.sessionStorage), ck: ck };
  }
  var sent = "";
  var diagSent = "";
  setInterval(function () {
    var t = scan();
    if (t) {
      if (t === sent) return;
      sent = t;
      // Канал 1: IPC (если у окна есть мост Tauri — не всегда на remote-странице).
      try {
        var inv = window.__TAURI__ && window.__TAURI__.core && window.__TAURI__.core.invoke;
        if (inv) inv("token_found", { token: "Bearer " + t });
      } catch (e) {}
      // Канал 2 (надёжный, без IPC/capability): прокинуть токен через document.title,
      // Rust читает его в on_document_title_changed. Работает и на удалённой странице.
      try { document.title = "MDLTOKEN:Bearer " + t; } catch (e) {}
      return;
    }
    // eyJ-токена нет — раз на изменение выкладываем инвентарь хранилищ (только
    // имена ключей/кук, без значений) для диагностики не-JWT сайтов.
    try {
      var d = JSON.stringify(inventory());
      if (d !== diagSent) { diagSent = d; document.title = "MDLDIAG:" + d; }
    } catch (e) {}
  }, 1500);
})();
"#;

/// Префикс, которым скрипт-опросчик помечает `document.title` с пойманным токеном
/// (канал 2 — без IPC). Совпадает с CAPTURE_SCRIPT.
const TITLE_TOKEN_PREFIX: &str = "MDLTOKEN:";

/// Префикс диагностики: инвентарь хранилищ окна логина (имена ключей/кук).
const TITLE_DIAG_PREFIX: &str = "MDLDIAG:";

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
    tracing::info!(source = %source_id, url, "открываю окно логина, жду захват токена");
    *CURRENT_SOURCE.lock().expect("mutex не отравлен") = source_id.clone();
    // Переоткрытие = свежий сессионный захват для этого источника.
    SESSION_CAPTURED
        .lock()
        .expect("mutex не отравлен")
        .retain(|s| s != &source_id);
    *LAST_CAPTURE.lock().expect("mutex не отравлен") = None;
    *SSO_RESUMED.lock().expect("mutex не отравлен") = false;
    *LAST_JAR_LOG.lock().expect("mutex не отравлен") = String::new();
    start_cookie_poll(app.clone(), source_id.clone());

    // Одна активная вкладка: если окно уже есть — просто ведём его на новый сайт
    // (инъектированный скрипт перезапускается на каждой загрузке страницы).
    if let Some(w) = app.get_webview_window(LOGIN_LABEL) {
        if let Some(p) = app.get_webview_window(LOGIN_POPUP_LABEL) {
            let _ = p.close(); // старый OAuth-попап от прошлого сайта не нужен
        }
        w.navigate(parsed).map_err(|e| e.to_string())?;
        let _ = w.set_focus();
        return Ok(());
    }
    let app_for_popup = app.clone();
    WebviewWindowBuilder::new(&app, LOGIN_LABEL, WebviewUrl::External(parsed))
        .title(format!("Вход: {source_id} — захват токена (dev)"))
        .inner_size(1100.0, 820.0)
        .user_agent(crate::LOGIN_USER_AGENT)
        .initialization_script(CAPTURE_SCRIPT)
        // Вход на SSO-домене закончился профилем, а не возвратом на зеркало
        // (пользователь уже был залогинен в GroupLe) — доводим SSO сами.
        .on_page_load(|w, payload| {
            if payload.event() == tauri::webview::PageLoadEvent::Finished {
                resume_sso_if_stuck(w, payload.url());
            }
        })
        // Канал 2 захвата: скрипт кладёт токен в document.title (без IPC), читаем
        // здесь. Надёжнее IPC — у remote-страницы моста Tauri может не быть.
        .on_document_title_changed(|w, title| {
            if let Some(tok) = title.strip_prefix(TITLE_TOKEN_PREFIX) {
                tracing::info!("token via document.title: канал 2 сработал");
                // Не оставляем токен в заголовке окна.
                let _ = w.set_title("Вход — проверяю…");
                store_captured_token(w.app_handle(), tok);
            } else if let Some(diag) = title.strip_prefix(TITLE_DIAG_PREFIX) {
                // JWT в хранилищах не найден — сайт может держать токен в куке.
                tracing::debug!(storage = %diag, "JS-хранилища окна логина (нет JWT)");
                handle_login_cookies(w.app_handle().clone());
            }
        })
        // Соцлогин («Войти через Google/VK/…») делает `window.open` — вебвью по
        // умолчанию попапы блокирует, и кнопка «ничего не делает». Открываем
        // настоящее дочернее окно, разделяющее cookie-store: OAuth-callback
        // (`window.opener.postMessage` + `window.close()`) отрабатывает как в
        // браузере, а mangalib кладёт JWT в localStorage главного окна — его и
        // ловит поллер. Порт `on_new_window` из top-video-downloader.
        .on_new_window(move |target, features| {
            if let Some(existing) = app_for_popup.get_webview_window(LOGIN_POPUP_LABEL) {
                let _ = existing.close();
            }
            let builder = WebviewWindowBuilder::new(
                &app_for_popup,
                LOGIN_POPUP_LABEL,
                WebviewUrl::External(target),
            )
            .title("Вход")
            .window_features(features)
            .user_agent(crate::LOGIN_USER_AGENT)
            .inner_size(520.0, 640.0)
            .center()
            .on_document_title_changed(|w, title| {
                let _ = w.set_title(&title);
            });
            match builder.build() {
                Ok(window) => tauri::webview::NewWindowResponse::Create { window },
                Err(_) => tauri::webview::NewWindowResponse::Allow,
            }
        })
        .build()
        .map_err(|e| e.to_string())?;
    Ok(())
}

/// Таймер опроса кук окна входа (см. [`SESSION_POLL_SOURCES`]). Живёт, пока окно
/// открыто, на нём тот же сайт и не открыли окно заново. Сам захват — тот же
/// [`handle_login_cookies`] (off-thread `cookies()`, дедуп по паре сайт+токен).
fn start_cookie_poll(app: tauri::AppHandle, source_id: String) {
    use std::sync::atomic::Ordering;
    let gen = POLL_GEN.fetch_add(1, Ordering::SeqCst) + 1;
    if !polls_cookies(&source_id) {
        return;
    }
    tracing::debug!(source = %source_id, "опрос кук окна входа запущен");
    tauri::async_runtime::spawn(async move {
        loop {
            tokio::time::sleep(COOKIE_POLL_EVERY).await;
            let alive = POLL_GEN.load(Ordering::SeqCst) == gen
                && *CURRENT_SOURCE.lock().expect("mutex не отравлен") == source_id
                && app.get_webview_window(LOGIN_LABEL).is_some();
            if !alive {
                tracing::debug!(source = %source_id, "опрос кук окна входа остановлен");
                return;
            }
            handle_login_cookies(app.clone());
        }
    });
}

/// Сохранить пойманный токен для текущего источника и уведомить UI. Общий путь
/// для обоих каналов захвата (IPC `token_found` и `document.title`). Идемпотентен.
fn store_captured_token(app: &tauri::AppHandle, token: &str) {
    let source_id = CURRENT_SOURCE.lock().expect("mutex не отравлен").clone();
    if source_id.is_empty() {
        tracing::debug!("токен пойман, но источник неизвестен (окно логина не открывали) — игнор");
        return;
    }
    // Дедуп: оба канала и cookie-путь присылают один и тот же токен много раз —
    // проверяем каждую пару (сайт, токен) один раз за открытие окна.
    let pair = (source_id.clone(), token.to_string());
    {
        let mut last = LAST_CAPTURE.lock().expect("mutex не отравлен");
        if last.as_ref() == Some(&pair) {
            return;
        }
        *last = Some(pair);
    }
    let (app, token) = (app.clone(), token.to_string());
    tauri::async_runtime::spawn(async move { finish_capture(&app, &source_id, &token).await });
}

/// Последняя пара (сайт, токен), отданная на проверку. Сброс — в `open_login`.
static LAST_CAPTURE: Mutex<Option<(String, String)>> = Mutex::new(None);

/// Через сколько закрыть окно входа после «вход действует» (видно, что сохранилось).
const CLOSE_DELAY: std::time::Duration = std::time::Duration::from_millis(1500);

/// Проверить пойманный токен, сохранить и закрыть окно (D65: окно MangaLib
/// висело на «Авторизация» — токен давно сохранён, а окно об этом молчало).
/// Протухший токен (старый JWT в localStorage, гостевая сессия) не сохраняем —
/// ждём настоящего входа.
async fn finish_capture(app: &tauri::AppHandle, source_id: &str, token: &str) {
    use mangadl_core::login::{check_login_fresh, LoginState};
    let (state, rotated) = check_login_fresh(source_id, Some(token)).await;
    tracing::debug!(source = %source_id, ?state, rotated = rotated.is_some(), "проверка пойманного входа");
    // Сервер мог обновить сессию за проверку (ReadManga: remember-me) — пойманное
    // значение уже сожжено, хранить надо новое.
    let token = rotated.as_deref().unwrap_or(token);
    if state == LoginState::Expired {
        tracing::info!(source = %source_id, "пойман недействующий токен — жду вход");
        if let Some(w) = app.get_webview_window(LOGIN_LABEL) {
            let _ = w.set_title(&format!("Вход: {source_id} — войдите на сайте"));
        }
        return;
    }
    let stored = crate::account_hub::tokens().get(source_id).cloned();
    if stored.as_deref() != Some(token) {
        if let Err(e) = crate::account_hub::save_token(source_id, token) {
            tracing::warn!(source = %source_id, error = %e, "не удалось сохранить токен");
            return;
        }
        tracing::info!(source = %source_id, "🔑 токен пойман и сохранён");
    }
    // OAuth-попап отработал — закрываем, чтобы не висел поверх окна логина.
    if let Some(p) = app.get_webview_window(LOGIN_POPUP_LABEL) {
        let _ = p.close();
    }
    let valid = matches!(state, LoginState::Valid { .. });
    crate::logins::apply(
        app,
        vec![crate::logins::LoginRow {
            source_id: source_id.to_string(),
            state,
            checked_at: crate::logins::now_ms(),
        }],
    );
    // Основной UI (Settings) обновит список сохранённых токенов.
    let _ = app.emit("token://captured", source_id);
    let Some(w) = app.get_webview_window(LOGIN_LABEL) else {
        return;
    };
    if !valid {
        // Проверить не вышло (сеть) — сохранили, но решать пользователю.
        let _ = w.set_title("Вход сохранён — окно можно закрыть");
        return;
    }
    let _ = w.set_title("Вход сохранён — окно закроется");
    tokio::time::sleep(CLOSE_DELAY).await;
    // Пока ждали, окно могли увести на другой сайт — тогда не закрываем.
    if *CURRENT_SOURCE.lock().expect("mutex не отравлен") == source_id {
        let _ = w.close();
    }
}

/// Регистрируемая метка домена (SLD, предпоследний лейбл): `3.readmanga.ru` →
/// `readmanga`, `a.zazaza.me` → `zazaza`, `www.webtoons.com` → `webtoons`,
/// `senkuro.com` → `senkuro`. Устойчиво к поддоменам (первый лейбл дал бы «3»).
fn sld_label(host: &str) -> String {
    let parts: Vec<&str> = host.split('.').filter(|p| !p.is_empty()).collect();
    let n = parts.len();
    if n >= 2 {
        parts[n - 2].to_string()
    } else {
        parts.first().copied().unwrap_or("").to_string()
    }
}

/// Что делать с окном входа сессионного сайта на текущем URL.
#[derive(Debug, PartialEq, Eq)]
enum SessionStep {
    /// Собрать cookie-jar доменов с этими метками.
    Collect(Vec<String>),
    /// Окно на SSO-домене под входом, но до зеркала не вернулось — довести SSO.
    ResumeSso,
    /// Ждать: идёт вход на SSO-домене или URL окна неизвестен.
    Wait,
}

/// Чистое решение по URL окна: собирать куки, доводить SSO или ждать. Куки
/// SSO-домена в jar не берём — там своя `JSESSIONID`, она перетёрла бы куку
/// зеркала с тем же именем, а зеркалу чужая сессия не годится.
fn session_step(source_id: &str, window_url: Option<&tauri::Url>) -> SessionStep {
    let host_label = window_url
        .and_then(|u| u.host_str())
        .map(sld_label)
        .unwrap_or_default();
    let on_sso = SSO_HOSTS
        .iter()
        .any(|(id, l)| *id == source_id && !host_label.is_empty() && *l == host_label);
    if on_sso {
        let path = window_url.map(|u| u.path()).unwrap_or("");
        return if SSO_AUTH_PATHS.iter().any(|p| path.starts_with(p)) {
            SessionStep::Wait
        } else {
            SessionStep::ResumeSso
        };
    }
    // Домены фильтра: из login-URL И текущий домен окна — логин мог увести на
    // другой домен, сессия оседает там.
    let mut labels = Vec::new();
    for l in [source_domain_label(source_id), host_label] {
        if !l.is_empty() && !labels.contains(&l) {
            labels.push(l);
        }
    }
    if labels.is_empty() {
        SessionStep::Wait
    } else {
        SessionStep::Collect(labels)
    }
}

/// Окно застряло на SSO-домене под входом — один раз на открытие ведём его на
/// вход зеркала: SSO узнаёт сессию и сразу возвращает на зеркало с его кукой.
fn resume_sso_if_stuck(win: tauri::WebviewWindow, url: &tauri::Url) {
    let source_id = CURRENT_SOURCE.lock().expect("mutex не отравлен").clone();
    if session_step(&source_id, Some(url)) != SessionStep::ResumeSso {
        return;
    }
    {
        let mut resumed = SSO_RESUMED.lock().expect("mutex не отравлен");
        if *resumed {
            return;
        }
        *resumed = true;
    }
    let Some(target) = login_url(&source_id).and_then(|u| u.parse::<tauri::Url>().ok()) else {
        return;
    };
    tracing::info!(source = %source_id, from = %url, "вход на SSO есть, довожу до зеркала");
    let _ = win.set_title(&format!("Вход: {source_id} — возвращаю на сайт…"));
    // Не из колбэка загрузки страницы: навигация вне обработчика WebView2.
    tauri::async_runtime::spawn(async move {
        let _ = win.navigate(target);
    });
}

/// Метка домена сайта из его login-URL (для фильтра кук).
fn source_domain_label(source_id: &str) -> String {
    login_url(source_id)
        .and_then(|u| tauri::Url::parse(u).ok())
        .and_then(|u| u.host_str().map(sld_label))
        .unwrap_or_default()
}

/// Имена аналитических кук — не относятся к авторизации, отсекаем из jar.
/// (`__ddg`/антибот НЕ отсекаем — иногда нужны для прохождения защиты.)
const JUNK_COOKIE_PREFIXES: &[&str] = &[
    "_ym", "tmr", "_ga", "_gid", "_gat", "_gcl", "gtm", "_dd", "pcs", "_fbp", "_tt", "adrdel",
];

/// Обработка окна логина, когда JWT в хранилищах не найден. Читаем куки окна
/// off-thread (синхронный `cookies()` в главном потоке рискует дедлоком WebView2,
/// грабля из tvd). Для сайтов из [`COOKIE_TOKEN_SOURCES`] сохраняем именованную
/// куку как Bearer; иначе (сессионные сайты) собираем cookie-jar домена без
/// аналитики и сохраняем как `Cookie: …` (base_client шлёт его заголовком Cookie).
/// Сессионный jar захватываем один раз на открытие окна (сессии ротируются).
fn handle_login_cookies(app: tauri::AppHandle) {
    let source_id = CURRENT_SOURCE.lock().expect("mutex не отравлен").clone();
    if source_id.is_empty() {
        return;
    }
    let named = COOKIE_TOKEN_SOURCES
        .iter()
        .find(|(id, _, _)| *id == source_id)
        .copied();
    tauri::async_runtime::spawn(async move {
        let Some(win) = app.get_webview_window(LOGIN_LABEL) else {
            return;
        };
        let cookies = match win.cookies() {
            Ok(c) => c,
            Err(e) => {
                tracing::warn!(error = %e, "не удалось прочитать куки окна логина");
                return;
            }
        };
        // Известный cookie-токен сайт — берём именованную куку как Bearer.
        if let Some((_, cookie_name, domain_sub)) = named {
            if let Some(c) = cookies.iter().find(|c| {
                // Имя куки может прийти URL-кодированным (`auth%3Atoken`).
                c.name().replace("%3A", ":") == cookie_name
                    && c.domain().map(|d| d.contains(domain_sub)).unwrap_or(false)
            }) {
                store_captured_token(&app, &format!("Bearer {}", c.value()));
            }
            return;
        }
        // Сессионный сайт — один непустой захват на открытие (сессии ротируются).
        if SESSION_CAPTURED
            .lock()
            .expect("mutex не отравлен")
            .contains(&source_id)
        {
            return;
        }
        // Метка домена окна — по SLD (`1.grouple.co` → `grouple`; раньше брался
        // первый лейбл «1», и в jar попадал любой домен с единицей).
        let win_url = win.url().ok();
        let SessionStep::Collect(labels) = session_step(&source_id, win_url.as_ref()) else {
            // Окно на SSO-домене — куки зеркала ещё не выданы.
            let at = win_url.as_ref().map_or_else(String::new, |u| {
                format!("{}{}", u.host_str().unwrap_or(""), u.path())
            });
            log_jar_inventory(&source_id, &[format!("жду вход на SSO: {at}")]);
            return;
        };
        // Cookie-jar домена (без аналитики), дедуп по имени: "name=val; name=val".
        let mut jar: std::collections::BTreeMap<String, String> = std::collections::BTreeMap::new();
        let mut inventory = Vec::new();
        for c in &cookies {
            let in_domain = c
                .domain()
                .map(|d| labels.iter().any(|l| d.contains(l.as_str())))
                .unwrap_or(false);
            let is_junk = JUNK_COOKIE_PREFIXES.iter().any(|j| c.name().starts_with(j));
            let taken = in_domain && !is_junk;
            if taken {
                jar.insert(c.name().to_string(), c.value().to_string());
            }
            inventory.push(cookie_label(
                c.name(),
                c.domain(),
                c.path(),
                c.http_only(),
                taken,
            ));
        }
        log_jar_inventory(&source_id, &inventory);
        if jar.is_empty() {
            return; // куки ещё не появились — попробуем на следующем тике
        }
        // Сайтам с проверкой входа (readmanga/comx) гостевой jar не нужен:
        // захват повторяется, пока проверка не скажет «вход действует».
        if !mangadl_core::login::needs_login(&source_id) {
            SESSION_CAPTURED
                .lock()
                .expect("mutex не отравлен")
                .push(source_id.clone());
        }
        let header = jar
            .iter()
            .map(|(k, v)| format!("{k}={v}"))
            .collect::<Vec<_>>()
            .join("; ");
        store_captured_token(&app, &format!("Cookie: {header}"));
    });
}

/// Последний записанный в лог инвентарь кук окна (опрос идёт каждые 1.5 с —
/// пишем только изменения). Сброс — в `open_login`.
static LAST_JAR_LOG: Mutex<String> = Mutex::new(String::new());

/// Метка куки для лога — БЕЗ значения: `+name@domain/path(httponly)`;
/// `+` — взята в jar, `-` — отброшена (чужой домен или аналитика).
fn cookie_label(
    name: &str,
    domain: Option<&str>,
    path: Option<&str>,
    http_only: Option<bool>,
    taken: bool,
) -> String {
    format!(
        "{}{name}@{}{}{}",
        if taken { '+' } else { '-' },
        domain.unwrap_or("?"),
        path.unwrap_or(""),
        if http_only == Some(true) {
            "(httponly)"
        } else {
            ""
        }
    )
}

fn log_jar_inventory(source_id: &str, inventory: &[String]) {
    let line = inventory.join(" ");
    let mut last = LAST_JAR_LOG.lock().expect("mutex не отравлен");
    if *last != line {
        tracing::debug!(source = %source_id, cookies = %line, "куки окна входа");
        *last = line;
    }
}

/// Зовётся инъектированным скриптом при находке токена (канал 1 — IPC).
#[tauri::command]
pub fn token_found(app: tauri::AppHandle, token: String) -> Result<(), String> {
    tracing::info!("token_found (IPC): вызов дошёл до Rust");
    store_captured_token(&app, &token);
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    fn url(s: &str) -> tauri::Url {
        s.parse().expect("валидный URL")
    }

    #[test]
    fn sld_label_ignores_numeric_subdomains() {
        assert_eq!(sld_label("1.grouple.co"), "grouple");
        assert_eq!(sld_label("a.zazaza.me"), "zazaza");
        assert_eq!(sld_label("www.webtoons.com"), "webtoons");
        assert_eq!(sld_label("localhost"), "localhost");
    }

    #[test]
    fn cookie_log_label_has_no_value_and_polling_covers_session_sites() {
        assert_eq!(
            cookie_label(
                "remember_me",
                Some("a.zazaza.me"),
                Some("/"),
                Some(true),
                true
            ),
            "+remember_me@a.zazaza.me/(httponly)"
        );
        assert_eq!(
            cookie_label("_ym_uid", None, None, None, false),
            "-_ym_uid@?"
        );
        for id in ["readmanga", "comx", "remanga"] {
            assert!(polls_cookies(id), "{id}");
        }
        assert!(!polls_cookies("mangalib"));
    }

    #[test]
    fn readmanga_logs_in_on_live_mirror() {
        assert_eq!(source_domain_label("readmanga"), "zazaza");
    }

    #[test]
    fn readmanga_on_grouple_profile_resumes_sso() {
        for u in [
            "https://1.grouple.co/user/axelokosto",
            "https://3.grouple.co/",
            "https://3.grouple.co/private/index",
        ] {
            assert_eq!(
                session_step("readmanga", Some(&url(u))),
                SessionStep::ResumeSso,
                "{u}"
            );
        }
    }

    #[test]
    fn readmanga_waits_while_grouple_login_in_progress() {
        for u in [
            "https://3.grouple.co/internal/auth/login?siteId=1",
            "https://3.grouple.co/internal/auth/sso?siteId=1",
            "https://3.grouple.co/login/continueSso?siteId=1&targetUri=",
            "https://3.grouple.co/oauth2/telegram/callback",
        ] {
            assert_eq!(
                session_step("readmanga", Some(&url(u))),
                SessionStep::Wait,
                "{u}"
            );
        }
    }

    #[test]
    fn readmanga_on_mirror_collects_only_mirror_cookies() {
        assert_eq!(
            session_step("readmanga", Some(&url("https://a.zazaza.me/"))),
            SessionStep::Collect(vec!["zazaza".into()])
        );
    }

    #[test]
    fn other_sites_collect_login_and_window_domains() {
        // grouple — SSO только для readmanga; у comx свой путь без SSO.
        assert_eq!(
            session_step("comx", Some(&url("https://com-x.life/"))),
            SessionStep::Collect(vec!["com-x".into()])
        );
        assert_eq!(
            session_step("mangabuff", Some(&url("https://1.other.ru/x"))),
            SessionStep::Collect(vec!["mangabuff".into(), "other".into()])
        );
        assert_eq!(
            session_step("mangabuff", None),
            SessionStep::Collect(vec!["mangabuff".into()])
        );
        assert_eq!(session_step("нет-такого", None), SessionStep::Wait);
    }
}
