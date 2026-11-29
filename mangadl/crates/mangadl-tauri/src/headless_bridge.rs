//! WebviewBridge — реализация `HeadlessBridge` поверх скрытого окна Tauri
//! (docs/ARCHITECTURE.md, «Headless-мост»). Схема: навигация на страницу сайта →
//! init-скрипт ждёт отрисовки (селектор) → отдаёт HTML документа ИЛИ делает
//! in-page fetch (наследует куки и пройденный анти-бот) → возвращает результат
//! через `document.title` (канал окна логина: IPC/`__TAURI__` на удалённых
//! страницах НЕ инъектится — проверено и там, и живым прогоном моста).
//!
//! Титул не резиновый — результат передаётся чанками с ack: скрипт кладёт
//! base64 в `window.__MDLB` и ставит title `MDLB:R:<len>`; Rust тянет куски
//! `eval("document.title='MDLB:C:<off>:'+__MDLB.slice(...)")`, каждый следующий
//! запрашивается после получения предыдущего (события title не гонятся).
//!
//! Окно пересоздаётся под каждый запрос: init-скрипт несёт параметры запроса,
//! а профиль WebView2 общий — куки (пройденный DDoS-Guard) переживают окно.
//! Запросы сериализованы (одно webview-окно на приложение).

use std::sync::Mutex;
use std::time::Duration;

use async_trait::async_trait;
use base64::Engine;
use mangadl_core::bridge::{BridgeRequest, HeadlessBridge};
use mangadl_core::SourceError;
use tauri::{Manager, WebviewUrl, WebviewWindowBuilder};
use tokio::sync::oneshot;

/// Метка скрытого окна моста.
const BRIDGE_LABEL: &str = "bridge";

/// Запас Rust-таймаута поверх таймаута скрипта (чанк-передача больших HTML).
/// Скрипт 25 с + запас обязаны уложиться в внешний SOURCE_OP_TIMEOUT агрегатора
/// (30 с): иначе внешний таймаут рубит future раньше и мост не прибирается сам.
const RUST_TIMEOUT_MARGIN_MS: u64 = 3_000;

/// Размер чанка base64 в title (безопасно меньше лимитов заголовка окна).
const CHUNK: usize = 16 * 1024;

/// Состояние передачи текущего запроса (запросы сериализованы — максимум один).
struct Pending {
    tx: Option<oneshot::Sender<Result<String, String>>>,
    /// Накопленный base64 результата (приходит чанками).
    b64: String,
    /// Полная длина base64 из `MDLB:R:<len>`.
    total: usize,
}

static PENDING: Mutex<Option<Pending>> = Mutex::new(None);

/// Уборка запроса при любом выходе из `run` — в т.ч. когда внешний таймаут
/// дропнул future на `.await rx`: закрывает окно и сбрасывает PENDING.
struct BridgeCleanup(Option<tauri::WebviewWindow>);

impl Drop for BridgeCleanup {
    fn drop(&mut self) {
        if let Some(w) = self.0.take() {
            let _ = w.close();
        }
        *PENDING.lock().unwrap_or_else(|e| e.into_inner()) = None;
    }
}

/// Очередь к единственному скрытому окну (риск #6: сериализация запросов).
static TURN: tokio::sync::Mutex<()> = tokio::sync::Mutex::const_new(());

/// Init-скрипт окна моста. Перезапускается на каждой навигации (в т.ч. после
/// авто-редиректа DDoS-Guard) — челлендж-страницу пережидаем, на настоящей
/// делаем дело. `__CFG__` подставляется JSON-ом из [`BridgeRequest`].
const SCRIPT_TEMPLATE: &str = r#"
(function () {
  var CFG = __CFG__;
  var t0 = Date.now();
  // SPA сайта (mangahub — Vue) переписывает document.title на название тайтла,
  // затирая наш титул-канал во время передачи чанков -> зависание до таймаута.
  // Пока идём в режиме передачи, пропускаем в title только наши «MDLB:»-записи.
  var LOCK = false;
  try {
    var d = Object.getOwnPropertyDescriptor(Document.prototype, "title");
    if (d && d.set && d.get) {
      Object.defineProperty(document, "title", {
        configurable: true,
        get: function () { return d.get.call(document); },
        set: function (v) {
          if (!LOCK || (typeof v === "string" && v.indexOf("MDLB:") === 0)) {
            d.set.call(document, v);
          }
        }
      });
    }
  } catch (e) {}
  function b64(s) {
    var bytes = new TextEncoder().encode(s), bin = "";
    for (var i = 0; i < bytes.length; i += 0x8000) {
      bin += String.fromCharCode.apply(null, bytes.subarray(i, i + 0x8000));
    }
    return btoa(bin);
  }
  function send(ok, err) {
    try {
      LOCK = true; // с этого момента чужие записи в title игнорируются
      if (err != null) { document.title = "MDLB:E:" + b64(String(err)); return; }
      window.__MDLB = b64(ok);
      document.title = "MDLB:R:" + window.__MDLB.length;
    } catch (e) {
      try { document.title = "MDLB:E:" + b64(String(e)); } catch (e2) {}
    }
  }
  // Интерстишл DDoS-Guard: не шлём с него ни fetch, ни ошибки — страница сама
  // перезагрузится в настоящую, и скрипт запустится заново.
  function isChallenge() {
    try {
      return /ddos-?guard/i.test(document.title || "") ||
        !!document.querySelector('script[src*="ddos-guard"],link[href*="ddos-guard"],#ddg-iframe');
    } catch (e) { return false; }
  }
  function fetchAttempt(tries) {
    var f = CFG.fetch;
    fetch(f.url, {
      method: f.method,
      headers: f.headers || {},
      body: f.body == null ? undefined : f.body,
      credentials: "include"
    }).then(function (r) {
      return r.text().then(function (t) {
        if (r.ok) { send(t, null); return; }
        // Анти-бот мог ещё догружаться — пара повторов с паузой (риск #3).
        if (tries > 0) { setTimeout(function () { fetchAttempt(tries - 1); }, 1500); return; }
        // Кусок тела в ошибку: видно, кто ответил (DDoS-Guard html / JSON API).
        send(null, "HTTP " + r.status + " :: " + t.slice(0, 200));
      });
    }).catch(function (e) { send(null, String(e)); });
  }
  function domDiag() {
    try {
      return " [a=" + document.querySelectorAll("a").length +
        ", body=" + ((document.body && document.body.innerHTML.length) || 0) +
        ", title=«" + (document.title || "").slice(0, 60) + "»]";
    } catch (e) { return ""; }
  }
  var scrollY = 0;
  var timer = setInterval(function () {
    try {
      if (Date.now() - t0 > CFG.timeout) {
        clearInterval(timer);
        if (!CFG.fetch && !isChallenge() && document.body) {
          // Селектор не дождались — отдаём что отрисовалось: пустой результат
          // легитимен («глав нет», «ничего не найдено»), пусть решает парсер.
          send(document.documentElement.outerHTML, null);
        } else {
          send(null, (CFG.wait
            ? "таймаут: селектор «" + CFG.wait + "» не появился"
            : "таймаут ожидания страницы") + domDiag());
        }
        return;
      }
      if (document.readyState === "loading" || isChallenge()) return;
      // Ленивые SPA-компоненты грузятся по видимости/скроллу — прочёсываем
      // страницу окном просмотра (низ футером не заслоняем: позиция бежит).
      if (CFG.wait) {
        try {
          scrollY = (scrollY + 700) % Math.max(document.body.scrollHeight || 1, 1);
          window.scrollTo(0, scrollY);
          window.dispatchEvent(new Event("scroll"));
        } catch (e) {}
      }
      if (CFG.wait && !document.querySelector(CFG.wait)) return;
      clearInterval(timer);
      if (CFG.fetch) fetchAttempt(2);
      else send(document.documentElement.outerHTML, null);
    } catch (e) { clearInterval(timer); send(null, String(e)); }
  }, 300);
})();
"#;

fn build_script(req: &BridgeRequest) -> String {
    let fetch = req.fetch.as_ref().map(|f| {
        serde_json::json!({
            "url": f.url,
            "method": f.method,
            "headers": f.headers.iter().cloned()
                .collect::<std::collections::BTreeMap<String, String>>(),
            "body": f.body,
        })
    });
    let cfg = serde_json::json!({
        "wait": req.wait_selector,
        "fetch": fetch,
        "timeout": req.timeout_ms,
    });
    SCRIPT_TEMPLATE.replace("__CFG__", &cfg.to_string())
}

/// Сообщение титул-протокола (`MDLB:` — маркер моста, см. SCRIPT_TEMPLATE).
#[derive(Debug, PartialEq)]
enum TitleMsg {
    /// Ошибка шага (base64 текста).
    Err(String),
    /// Результат готов, ожидается `<len>` символов base64.
    Ready(usize),
    /// Чанк: смещение + кусок base64.
    Chunk(usize, String),
}

fn parse_title(title: &str) -> Option<TitleMsg> {
    if let Some(rest) = title.strip_prefix("MDLB:E:") {
        return Some(TitleMsg::Err(rest.to_string()));
    }
    if let Some(len) = title.strip_prefix("MDLB:R:") {
        return len.parse().ok().map(TitleMsg::Ready);
    }
    if let Some(rest) = title.strip_prefix("MDLB:C:") {
        let (off, data) = rest.split_once(':')?;
        return off
            .parse()
            .ok()
            .map(|o| TitleMsg::Chunk(o, data.to_string()));
    }
    None
}

fn b64_decode(s: &str) -> Result<String, String> {
    let bytes = base64::engine::general_purpose::STANDARD
        .decode(s)
        .map_err(|e| format!("мост: плохой base64: {e}"))?;
    String::from_utf8(bytes).map_err(|e| format!("мост: не-UTF8 ответ: {e}"))
}

/// Отдать результат ожидающему `run()` (повторные вызовы — no-op).
fn deliver(res: Result<String, String>) {
    if let Some(p) = PENDING.lock().expect("mutex не отравлен").as_mut() {
        if let Some(tx) = p.tx.take() {
            let _ = tx.send(res);
        }
    }
}

/// Попросить у страницы следующий чанк. eval — вне обработчика титула
/// (обработчик крутится в главном потоке, не блокируем его).
fn request_chunk(w: &tauri::WebviewWindow, offset: usize) {
    let js = format!(
        "document.title='MDLB:C:{offset}:'+window.__MDLB.slice({offset},{end})",
        end = offset + CHUNK
    );
    let w = w.clone();
    tauri::async_runtime::spawn(async move {
        let _ = w.eval(&js);
    });
}

/// Обработчик `document.title` окна моста — приёмная сторона протокола.
fn on_title(w: &tauri::WebviewWindow, title: &str) {
    match parse_title(title) {
        Some(TitleMsg::Err(b64)) => deliver(Err(b64_decode(&b64).unwrap_or_else(|e| e))),
        Some(TitleMsg::Ready(total)) => {
            tracing::debug!(total, "headless-мост: результат готов, тяну чанками");
            {
                let mut g = PENDING.lock().expect("mutex не отравлен");
                let Some(p) = g.as_mut() else { return };
                p.total = total;
                p.b64.clear();
            }
            if total == 0 {
                deliver(Ok(String::new()));
            } else {
                request_chunk(w, 0);
            }
        }
        Some(TitleMsg::Chunk(off, data)) => {
            let (done, next) = {
                let mut g = PENDING.lock().expect("mutex не отравлен");
                let Some(p) = g.as_mut() else { return };
                if off != p.b64.len() {
                    return; // дубль события title — игнор
                }
                p.b64.push_str(&data);
                (p.b64.len() >= p.total, p.b64.len())
            };
            if done {
                let b64 = PENDING
                    .lock()
                    .expect("mutex не отравлен")
                    .as_mut()
                    .map(|p| std::mem::take(&mut p.b64))
                    .unwrap_or_default();
                deliver(b64_decode(&b64));
            } else {
                request_chunk(w, next);
            }
        }
        None => {} // обычный титул страницы — не наш протокол
    }
}

pub struct WebviewBridge {
    app: tauri::AppHandle,
}

impl WebviewBridge {
    pub fn new(app: tauri::AppHandle) -> Self {
        Self { app }
    }

    /// Логическая позиция правого нижнего угла главного монитора под окно w×h
    /// (с полем 8px). Нет монитора — просто (40, 40).
    fn corner_pos(&self, w: f64, h: f64) -> (f64, f64) {
        const MARGIN: f64 = 8.0;
        if let Ok(Some(mon)) = self.app.primary_monitor() {
            let scale = mon.scale_factor();
            let sz = mon.size().to_logical::<f64>(scale);
            let x = (sz.width - w - MARGIN).max(0.0);
            let y = (sz.height - h - MARGIN).max(0.0);
            return (x, y);
        }
        (40.0, 40.0)
    }
}

/// Размер окна моста: достаточно, чтобы SPA считала себя «видимой» и дорисовала
/// ленивые блоки, но маленькое и в углу.
const BRIDGE_W: f64 = 420.0;
const BRIDGE_H: f64 = 560.0;

fn bridge_err(msg: String) -> SourceError {
    SourceError::Http("headless-мост".into(), msg)
}

#[async_trait]
impl HeadlessBridge for WebviewBridge {
    async fn run(&self, req: BridgeRequest) -> Result<String, SourceError> {
        let _turn = TURN.lock().await;
        let url: tauri::Url = req
            .url
            .parse()
            .map_err(|e| bridge_err(format!("плохой URL {}: {e}", req.url)))?;
        let (tx, rx) = oneshot::channel();
        *PENDING.lock().expect("mutex не отравлен") = Some(Pending {
            tx: Some(tx),
            b64: String::new(),
            total: 0,
        });
        let mut cleanup = BridgeCleanup(None);
        if let Some(w) = self.app.get_webview_window(BRIDGE_LABEL) {
            let _ = w.close();
        }
        tracing::debug!(url = %req.url, fetch = req.fetch.is_some(), "headless-мост: навигация");
        // ponytail: окно ВИДИМОЕ — в скрытом WebView2 стоят rAF/IntersectionObserver,
        // и ленивые SPA-компоненты (список глав mangahub) не рендерятся вовсе.
        // Прячем в правый нижний угол: маленькое, без фокуса и таскбар-кнопки,
        // всегда «под» главным окном — глаза не мозолит, но SPA рендерится.
        let (w, h) = (BRIDGE_W, BRIDGE_H);
        let (x, y) = self.corner_pos(w, h);
        let window = WebviewWindowBuilder::new(&self.app, BRIDGE_LABEL, WebviewUrl::External(url))
            .title("MangaDL: получаю данные сайта…")
            .inner_size(w, h)
            .position(x, y)
            .focused(false)
            .always_on_top(false)
            .skip_taskbar(true)
            .user_agent(crate::LOGIN_USER_AGENT)
            .initialization_script(build_script(&req))
            .on_document_title_changed(|w, title| on_title(&w, &title))
            .build()
            .map_err(|e| bridge_err(format!("окно моста не создалось: {e}")))?;
        let total = Duration::from_millis(req.timeout_ms + RUST_TIMEOUT_MARGIN_MS);
        cleanup.0 = Some(window);
        let got = tokio::time::timeout(total, rx).await;
        drop(cleanup);
        match got {
            Err(_) => Err(bridge_err(format!(
                "таймаут {} мс — страница не ответила",
                total.as_millis()
            ))),
            Ok(Err(_)) => Err(bridge_err("канал моста закрылся без ответа".into())),
            Ok(Ok(Ok(v))) => {
                tracing::debug!(bytes = v.len(), "headless-мост: получен результат");
                Ok(v)
            }
            Ok(Ok(Err(e))) => Err(bridge_err(e)),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn title_protocol_parses_and_ignores_foreign() {
        assert_eq!(parse_title("MDLB:R:123"), Some(TitleMsg::Ready(123)));
        assert_eq!(
            parse_title("MDLB:C:16384:AAAA"),
            Some(TitleMsg::Chunk(16384, "AAAA".into()))
        );
        assert_eq!(
            parse_title("MDLB:E:0J7RiNC40LHQutCw"),
            Some(TitleMsg::Err("0J7RiNC40LHQutCw".into()))
        );
        assert_eq!(parse_title("Berserk — читать онлайн"), None);
        assert_eq!(parse_title("MDLB:R:not-a-number"), None);
    }

    #[test]
    fn b64_roundtrip_utf8() {
        // как кодирует JS: base64 от UTF-8 байтов.
        let src = "<html>Глава 700.5</html>";
        let b64 = base64::engine::general_purpose::STANDARD.encode(src);
        assert_eq!(b64_decode(&b64).expect("decode"), src);
        assert!(b64_decode("не base64!").is_err());
    }

    // Один тест на доставку: PENDING — общий статик, параллельные тесты гонялись бы.
    #[test]
    fn deliver_sends_once_and_tolerates_absence() {
        deliver(Ok("сирота".into())); // без ожидающего запроса — no-op

        let (tx, rx) = oneshot::channel();
        *PENDING.lock().expect("mutex") = Some(Pending {
            tx: Some(tx),
            b64: String::new(),
            total: 0,
        });
        deliver(Ok("раз".into()));
        deliver(Ok("два (игнор)".into()));
        assert_eq!(rx.blocking_recv().expect("канал"), Ok("раз".into()));
        *PENDING.lock().expect("mutex") = None;

        // Drop-guard чистит PENDING (окна в тесте нет — закрытие проверить нельзя).
        let (tx, _rx) = oneshot::channel();
        *PENDING.lock().expect("mutex") = Some(Pending {
            tx: Some(tx),
            b64: String::new(),
            total: 0,
        });
        drop(BridgeCleanup(None));
        assert!(PENDING.lock().expect("mutex").is_none());
    }

    #[test]
    fn script_embeds_request_config() {
        let script = build_script(&BridgeRequest {
            url: "https://mangahub.ru/title/x/chapters".into(),
            wait_selector: Some(r#"a[href^="/read/"]"#.into()),
            fetch: None,
            timeout_ms: 25_000,
        });
        assert!(script.contains(r#""wait":"a[href^=\"/read/\"]""#));
        assert!(script.contains(r#""fetch":null"#));
        assert!(!script.contains("__CFG__"));
    }
}
