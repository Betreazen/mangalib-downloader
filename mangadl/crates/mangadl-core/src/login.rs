//! Проверка действительности входа на сайт (D65 п.4): дешёвый запрос «кто я»
//! там, где вход реально нужен. Сеть/таймаут/непонятный ответ — `Unknown`,
//! а не `Expired`: «войдите заново» просим, только когда сайт явно не узнал нас.

use std::time::Duration;

use serde::{Deserialize, Serialize};
use serde_json::Value;

use crate::config;
use crate::sources::{
    base_client, base_client_accept, comx, liblib, readmanga, session_client, HTML_ACCEPT,
};

/// Состояние входа на сайт.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "state", rename_all = "snake_case")]
pub enum LoginState {
    /// Сайт узнал нас; имя аккаунта — если сайт его отдал.
    Valid {
        #[serde(default, skip_serializing_if = "Option::is_none")]
        account: Option<String>,
    },
    /// Токен есть, но сайт его больше не принимает — нужен вход заново.
    Expired,
    /// Вход сайту нужен, а токена нет.
    Missing,
    /// Сайт работает без входа.
    NotNeeded,
    /// Проверить не вышло (сеть, анти-бот, проверка не сделана).
    Unknown { reason: String },
}

/// Сайты, которым вход нужен (18+, платные главы, анти-бот за сессией).
/// Остальным токен не нужен — UI показывает их строкой «вход не нужен».
/// ReadManga — без входа (D75): поиск, тайтлы и главы отдаются гостю, а сессию
/// окна входа сайт от приложения не принимает (cookie верные, ответ гостевой).
pub const LOGIN_SITES: &[&str] = &["mangalib", "yaoilib", "hentailib", "remanga", "comx"];

pub fn needs_login(source_id: &str) -> bool {
    LOGIN_SITES.contains(&source_id)
}

/// Один запрос проверки — не дольше этого (обычный таймаут ядра 30 с).
const CHECK_TIMEOUT: Duration = Duration::from_secs(15);

const REMANGA_API: &str = "https://api.remanga.org/api";

/// Проверить вход на сайт по его токену (как он лежит в tokens.json).
pub async fn check_login(source_id: &str, token: Option<&str>) -> LoginState {
    if !needs_login(source_id) {
        return LoginState::NotNeeded;
    }
    let Some(token) = token.map(str::trim).filter(|t| !t.is_empty()) else {
        return LoginState::Missing;
    };
    // JWT с прошедшим exp — протух без всякой сети.
    if jwt_exp(token).is_some_and(|exp| exp <= chrono::Utc::now().timestamp()) {
        return LoginState::Expired;
    }
    let lib = [&liblib::MANGALIB, &liblib::YAOILIB, &liblib::HENTAILIB]
        .into_iter()
        .find(|s| s.id == source_id);
    if let Some(site) = lib {
        return check_lib(liblib::LIB_API_BASE, site, token).await;
    }
    match source_id {
        "remanga" => check_remanga(REMANGA_API, token).await,
        "comx" => check_comx(comx::BASE_URL, token).await,
        "readmanga" => check_readmanga(readmanga::BASE_URL, token).await,
        _ => LoginState::Unknown {
            reason: "проверка входа для этого сайта не сделана".into(),
        },
    }
}

/// `exp` (unix-секунды) из JWT, если токен — JWT (`Bearer eyJ…` или голый).
pub fn jwt_exp(token: &str) -> Option<i64> {
    use base64::Engine as _;
    let t = token.trim();
    let t = t
        .strip_prefix("Bearer ")
        .or_else(|| t.strip_prefix("bearer "))
        .unwrap_or(t);
    let mut parts = t.split('.');
    let (_, payload, _) = (parts.next()?, parts.next()?, parts.next()?);
    let raw = base64::engine::general_purpose::URL_SAFE_NO_PAD
        .decode(payload.trim_end_matches('='))
        .ok()?;
    let v: Value = serde_json::from_slice(&raw).ok()?;
    v.get("exp")
        .and_then(|e| e.as_i64().or_else(|| e.as_f64().map(|f| f as i64)))
}

fn unknown(reason: impl Into<String>) -> LoginState {
    LoginState::Unknown {
        reason: reason.into(),
    }
}

fn net_err(e: reqwest::Error) -> LoginState {
    if e.is_timeout() {
        unknown("сайт не ответил")
    } else {
        unknown(format!("нет связи с сайтом: {e}"))
    }
}

/// Имя аккаунта из JSON «кто я»: `data`/`content`/корень → `username`.
fn json_account(body: &str) -> Option<String> {
    let v: Value = serde_json::from_str(body).ok()?;
    let name = [v.get("data"), v.get("content"), Some(&v)]
        .into_iter()
        .flatten()
        .find_map(|o| o.get("username").and_then(Value::as_str))
        .filter(|s| !s.is_empty())
        .map(str::to_string);
    name
}

/// *Lib: `GET api.cdnlibs.org/api/auth/me` — 200 `{data:{username}}`, 401 «не авторизованы».
pub async fn check_lib(api: &str, site: &liblib::LibSite, token: &str) -> LoginState {
    let client = base_client(config::USER_AGENT, Some(&liblib::normalize_token(token)));
    let resp = client
        .get(format!("{api}/auth/me"))
        .header("site-id", site.site_id.to_string())
        .header("referer", "https://mangalib.me/")
        .header("origin", "https://mangalib.me")
        .timeout(CHECK_TIMEOUT)
        .send()
        .await;
    json_verdict(resp).await
}

/// ReManga: `GET api.remanga.org/api/v2/users/current/` с Bearer (кука `auth:token`).
pub async fn check_remanga(api: &str, token: &str) -> LoginState {
    let client = base_client(config::USER_AGENT, Some(token));
    let resp = client
        .get(format!("{api}/v2/users/current/"))
        .header("referer", "https://remanga.org/")
        .timeout(CHECK_TIMEOUT)
        .send()
        .await;
    json_verdict(resp).await
}

/// Общий разбор JSON-ответа «кто я»: 200 — вход есть, 401 — протух.
async fn json_verdict(resp: reqwest::Result<reqwest::Response>) -> LoginState {
    let resp = match resp {
        Ok(r) => r,
        Err(e) => return net_err(e),
    };
    match resp.status().as_u16() {
        200 => LoginState::Valid {
            account: json_account(&resp.text().await.unwrap_or_default()),
        },
        401 => LoginState::Expired,
        s => unknown(format!("сайт ответил HTTP {s}")),
    }
}

/// Com-x (DLE): главная под логином несёт ссылку выхода и `login__name`.
/// Анти-бот-заглушка `/_c` или Cloudflare-челлендж = сессия больше не годится.
pub async fn check_comx(base: &str, token: &str) -> LoginState {
    let client = base_client_accept(config::USER_AGENT, Some(token), HTML_ACCEPT);
    let resp = match client
        .get(format!("{base}/"))
        .header("referer", format!("{base}/"))
        .timeout(CHECK_TIMEOUT)
        .send()
        .await
    {
        Ok(r) => r,
        Err(e) => return net_err(e),
    };
    if resp.url().path().starts_with("/_c") {
        return LoginState::Expired;
    }
    let status = resp.status().as_u16();
    let html = resp.text().await.unwrap_or_default();
    if html.contains("Just a moment") || html.contains("cf-challenge-running") {
        return LoginState::Expired;
    }
    if status != 200 {
        return unknown(format!("сайт ответил HTTP {status}"));
    }
    if !html.contains("action=logout") {
        return LoginState::Expired;
    }
    LoginState::Valid {
        account: between(&html, "class=\"login__name\">", "<"),
    }
}

/// Как [`check_login`], но ещё отдаёт токен, если сервер его обновил за время
/// проверки (ротация сессии ReadManga через `Set-Cookie`). Кто сохраняет
/// пойманный токен сам (окно входа), должен сохранить именно этот — старый уже
/// сожжён.
pub async fn check_login_fresh(
    source_id: &str,
    token: Option<&str>,
) -> (LoginState, Option<String>) {
    match token.map(str::trim).filter(|t| !t.is_empty()) {
        Some(t) if source_id == readmanga::ID => {
            let (state, now) = check_readmanga_fresh(readmanga::BASE_URL, t).await;
            (state, Some(now).filter(|n| n != t))
        }
        _ => (check_login(source_id, token).await, None),
    }
}

/// ReadManga (GroupLE): у гостя в шапке ссылка «Вход» `href='/internal/auth'`.
/// Домен ротируется (сейчас `a.zazaza.me`, см. `readmanga::BASE_URL`), а reqwest снимает
/// Cookie при переходе на чужой хост — поэтому сначала узнаём зеркало без
/// куки и только потом идём на него с сессией.
pub async fn check_readmanga(base: &str, token: &str) -> LoginState {
    check_readmanga_fresh(base, token).await.0
}

/// [`check_readmanga`] + токен после проверки. Куки идут через общий jar
/// (`session_jar`): ответный `Set-Cookie` (ротация `remember_me`/`JSESSIONID`)
/// попадает в jar и в приёмник ротации, повтор сожжённого значения исключён.
pub async fn check_readmanga_fresh(base: &str, token: &str) -> (LoginState, String) {
    let origin = match mirror_origin(base).await {
        Ok(o) => o,
        Err(e) => return (net_err(e), token.to_string()),
    };
    let jar = crate::session_jar::SessionJar::shared(readmanga::ID, token, &origin);
    let client = match &jar {
        // remember-me шлём всегда: обновлённый токен вернём вызывающему.
        Some(j) => session_client(j.clone(), config::USER_AGENT, HTML_ACCEPT, true),
        None => base_client_accept(config::USER_AGENT, Some(token), HTML_ACCEPT),
    };
    let now_token = || {
        jar.as_ref()
            .map_or_else(|| token.to_string(), |j| j.token())
    };
    let resp = match client
        .get(format!("{origin}/"))
        .header("referer", format!("{origin}/"))
        .timeout(CHECK_TIMEOUT)
        .send()
        .await
    {
        Ok(r) => r,
        Err(e) => return (net_err(e), now_token()),
    };
    let status = resp.status().as_u16();
    let final_url = resp.url().to_string();
    let html = resp.text().await.unwrap_or_default();
    let guest = html.contains("href='/internal/auth'") || html.contains("href=\"/internal/auth\"");
    tracing::debug!(
        status,
        url = %final_url,
        guest_marker = guest,
        ddos_guard = html.contains("ddos-guard"),
        bytes = html.len(),
        "проверка входа readmanga"
    );
    let state = if status != 200 || !html.contains("</html>") || html.contains("ddos-guard") {
        unknown(format!("сайт ответил HTTP {status} без страницы"))
    } else if guest {
        LoginState::Expired
    } else {
        LoginState::Valid { account: None }
    };
    (state, now_token())
}

/// Origin, на который сайт уводит редиректом (или сам `base`).
async fn mirror_origin(base: &str) -> reqwest::Result<String> {
    let client = crate::http::client_builder()
        .user_agent(config::USER_AGENT)
        .redirect(reqwest::redirect::Policy::none())
        .build()?;
    let resp = client
        .get(format!("{base}/"))
        .timeout(CHECK_TIMEOUT)
        .send()
        .await?;
    let to = resp
        .headers()
        .get(reqwest::header::LOCATION)
        .and_then(|l| l.to_str().ok())
        .and_then(|l| resp.url().join(l).ok());
    Ok(match to {
        Some(u) => u.origin().ascii_serialization(),
        None => base.trim_end_matches('/').to_string(),
    })
}

fn between(s: &str, start: &str, end: &str) -> Option<String> {
    let from = s.find(start)? + start.len();
    let len = s[from..].find(end)?;
    Some(s[from..from + len].trim().to_string()).filter(|n| !n.is_empty())
}

#[cfg(test)]
mod tests {
    use super::*;
    use wiremock::matchers::{header, method, path};
    use wiremock::{Mock, MockServer, ResponseTemplate};

    /// JWT с данным payload (подпись не проверяется — только разбор).
    fn jwt(payload: &str) -> String {
        use base64::Engine as _;
        let e = base64::engine::general_purpose::URL_SAFE_NO_PAD;
        format!(
            "Bearer {}.{}.c2lnbmF0dXJl",
            e.encode(r#"{"alg":"HS256"}"#),
            e.encode(payload)
        )
    }

    #[test]
    fn jwt_exp_parses_bearer_and_bare_tokens() {
        assert_eq!(jwt_exp(&jwt(r#"{"exp":1787216404}"#)), Some(1787216404));
        let bare = jwt(r#"{"exp":12.5}"#).replace("Bearer ", "");
        assert_eq!(jwt_exp(&bare), Some(12));
        assert_eq!(jwt_exp(&jwt(r#"{"sub":"1"}"#)), None);
        assert_eq!(jwt_exp("Cookie: sid=abc"), None);
        assert_eq!(jwt_exp("Bearer K3abc"), None);
    }

    #[tokio::test]
    async fn expired_jwt_and_missing_token_decided_without_network() {
        let old = jwt(r#"{"exp":1000}"#);
        assert_eq!(
            check_login("mangalib", Some(&old)).await,
            LoginState::Expired
        );
        assert_eq!(check_login("remanga", None).await, LoginState::Missing);
        assert_eq!(check_login("comx", Some("  ")).await, LoginState::Missing);
        assert_eq!(
            check_login("senkuro", Some("Bearer x")).await,
            LoginState::NotNeeded
        );
    }

    #[tokio::test]
    async fn lib_me_valid_expired_and_server_error() {
        let srv = MockServer::start().await;
        Mock::given(method("GET"))
            .and(path("/auth/me"))
            .and(header("authorization", "Bearer good"))
            .and(header("site-id", "4"))
            .respond_with(
                ResponseTemplate::new(200)
                    .set_body_string(r#"{"data":{"id":1,"username":"neko"}}"#),
            )
            .mount(&srv)
            .await;
        Mock::given(method("GET"))
            .and(path("/auth/me"))
            .and(header("authorization", "Bearer bad"))
            .respond_with(ResponseTemplate::new(401).set_body_string(
                r#"{"data":{"toast":{"type":"error","message":"Вы не авторизованы"}}}"#,
            ))
            .mount(&srv)
            .await;
        Mock::given(method("GET"))
            .and(path("/auth/me"))
            .respond_with(ResponseTemplate::new(503))
            .mount(&srv)
            .await;
        let site = &liblib::HENTAILIB;
        assert_eq!(
            check_lib(&srv.uri(), site, "good").await,
            LoginState::Valid {
                account: Some("neko".into())
            }
        );
        assert_eq!(
            check_lib(&srv.uri(), site, "bad").await,
            LoginState::Expired
        );
        assert!(matches!(
            check_lib(&srv.uri(), site, "other").await,
            LoginState::Unknown { .. }
        ));
    }

    #[tokio::test]
    async fn remanga_current_user() {
        let srv = MockServer::start().await;
        Mock::given(method("GET"))
            .and(path("/v2/users/current/"))
            .and(header("authorization", "Bearer ok"))
            .respond_with(ResponseTemplate::new(200).set_body_string(r#"{"id":7,"username":"r"}"#))
            .mount(&srv)
            .await;
        Mock::given(method("GET"))
            .and(path("/v2/users/current/"))
            .respond_with(
                ResponseTemplate::new(401)
                    .set_body_string(r#"{"detail":{"code":"not_authenticated"}}"#),
            )
            .mount(&srv)
            .await;
        assert_eq!(
            check_remanga(&srv.uri(), "Bearer ok").await,
            LoginState::Valid {
                account: Some("r".into())
            }
        );
        assert_eq!(
            check_remanga(&srv.uri(), "Bearer old").await,
            LoginState::Expired
        );
    }

    #[tokio::test]
    async fn no_network_is_unknown_not_expired() {
        // Порт 9 (discard) на localhost закрыт — соединение отвергается.
        let st = check_remanga("http://127.0.0.1:9", "Bearer x").await;
        assert!(matches!(st, LoginState::Unknown { .. }), "{st:?}");
    }

    #[tokio::test]
    async fn comx_logout_link_means_valid_antibot_means_expired() {
        let srv = MockServer::start().await;
        Mock::given(method("GET"))
            .and(path("/"))
            .and(header("cookie", "sid=ok"))
            .respond_with(ResponseTemplate::new(200).set_body_string(
                r#"<div class="login__name">betreazen</div><a href="/index.php?action=logout">"#,
            ))
            .mount(&srv)
            .await;
        Mock::given(method("GET"))
            .and(path("/"))
            .respond_with(ResponseTemplate::new(302).insert_header("location", "/_c?t=abc&u=%2F"))
            .mount(&srv)
            .await;
        Mock::given(method("GET"))
            .and(path("/_c"))
            .respond_with(ResponseTemplate::new(404).set_body_string("заглушка"))
            .mount(&srv)
            .await;
        assert_eq!(
            check_comx(&srv.uri(), "Cookie: sid=ok").await,
            LoginState::Valid {
                account: Some("betreazen".into())
            }
        );
        assert_eq!(
            check_comx(&srv.uri(), "Cookie: sid=old").await,
            LoginState::Expired
        );
    }

    #[tokio::test]
    async fn readmanga_follows_mirror_with_cookie_and_spots_guest() {
        let base = MockServer::start().await;
        let mirror = MockServer::start().await;
        Mock::given(method("GET"))
            .respond_with(
                ResponseTemplate::new(301).insert_header("location", format!("{}/", mirror.uri())),
            )
            .mount(&base)
            .await;
        Mock::given(method("GET"))
            .and(path("/"))
            .and(header("cookie", "JSESSIONID=ok"))
            .respond_with(
                ResponseTemplate::new(200)
                    .set_body_string("<html><a href='/user/1'>профиль</a></html>"),
            )
            .mount(&mirror)
            .await;
        Mock::given(method("GET"))
            .and(path("/"))
            .respond_with(ResponseTemplate::new(200).set_body_string(
                "<html><a class='nav-header-btn' href='/internal/auth'  >Вход</a></html>",
            ))
            .mount(&mirror)
            .await;
        assert_eq!(
            check_readmanga(&base.uri(), "Cookie: JSESSIONID=ok").await,
            LoginState::Valid { account: None }
        );
        assert_eq!(
            check_readmanga(&base.uri(), "Cookie: JSESSIONID=old").await,
            LoginState::Expired
        );
    }

    /// Зеркало с Spring persistent remember-me: каждый вход по `remember_me`
    /// выдаёт новое значение (и новую `JSESSIONID`), повтор старого — гость.
    struct RotatingMirror {
        valid: std::sync::Mutex<String>,
        n: std::sync::atomic::AtomicUsize,
    }

    impl wiremock::Respond for RotatingMirror {
        fn respond(&self, req: &wiremock::Request) -> ResponseTemplate {
            let cookie = req
                .headers
                .get("cookie")
                .and_then(|v| v.to_str().ok())
                .unwrap_or_default()
                .to_string();
            let mut valid = self.valid.lock().unwrap();
            if !cookie
                .split("; ")
                .any(|kv| kv == format!("remember_me={valid}"))
            {
                return ResponseTemplate::new(200)
                    .set_body_string("<html><a href='/internal/auth'>Вход</a></html>");
            }
            let n = self.n.fetch_add(1, std::sync::atomic::Ordering::SeqCst) + 2;
            *valid = format!("r{n}");
            ResponseTemplate::new(200)
                .append_header(
                    "set-cookie",
                    format!("remember_me=r{n}; Max-Age=2592000; Path=/; HttpOnly").as_str(),
                )
                .append_header("set-cookie", format!("JSESSIONID=s{n}; Path=/").as_str())
                .set_body_string("<html><a href='/user/1'>профиль</a></html>")
        }
    }

    #[tokio::test]
    async fn readmanga_rotated_remember_me_survives_repeated_checks() {
        let mirror = MockServer::start().await;
        Mock::given(method("GET"))
            .and(path("/"))
            .respond_with(RotatingMirror {
                valid: std::sync::Mutex::new("r1".into()),
                n: Default::default(),
            })
            .mount(&mirror)
            .await;
        let first = "Cookie: JSESSIONID=s1; remember_me=r1; __ddg1_=d";
        let (st, t1) = check_readmanga_fresh(&mirror.uri(), first).await;
        assert_eq!(st, LoginState::Valid { account: None });
        assert_eq!(t1, "Cookie: JSESSIONID=s2; remember_me=r2; __ddg1_=d");
        // Второй раз с обновлённым jar — снова вход (а не «гость» от повтора r1).
        let (st, t2) = check_readmanga_fresh(&mirror.uri(), &t1).await;
        assert_eq!(st, LoginState::Valid { account: None });
        assert!(t2.contains("remember_me=r3"), "{t2}");
        // Даже снимок токена до ротации не повторяет сожжённое r1.
        assert_eq!(
            check_readmanga(&mirror.uri(), first).await,
            LoginState::Valid { account: None }
        );
    }

    #[test]
    fn state_serializes_flat_with_tag() {
        let v = serde_json::to_value(LoginState::Valid {
            account: Some("a".into()),
        })
        .unwrap();
        assert_eq!(v, serde_json::json!({"state": "valid", "account": "a"}));
        assert_eq!(
            serde_json::to_value(LoginState::NotNeeded).unwrap(),
            serde_json::json!({"state": "not_needed"})
        );
    }
}
