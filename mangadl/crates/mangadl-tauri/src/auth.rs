//! Вход через Google на ПК (спека S1 §7): системный браузер + loopback + PKCE.
//! Встроенный webview не годится: Google режет в нём OAuth (disallowed_useragent).
use std::collections::HashMap;
use std::time::Duration;

use base64::Engine;
use sha2::{Digest, Sha256};
use tokio::io::{AsyncReadExt, AsyncWriteExt};

const TIMEOUT: Duration = Duration::from_secs(300);
const GOOGLE_AUTH: &str = "https://accounts.google.com/o/oauth2/v2/auth";
const GOOGLE_TOKEN: &str = "https://oauth2.googleapis.com/token";
const DONE_PAGE: &str = "<!doctype html><meta charset=utf-8><title>MangaDL</title>\
<body style=\"font:16px sans-serif;padding:3em\">Вход выполнен. Можно вернуться в MangaDL.</body>";

pub struct OAuthClient {
    pub client_id: String,
    pub client_secret: String,
    pub auth_url: String,
    pub token_url: String,
}

fn env_or_build(name: &str, built: Option<&'static str>) -> Option<String> {
    std::env::var(name)
        .ok()
        .filter(|v| !v.is_empty())
        .or_else(|| built.map(String::from))
}

impl OAuthClient {
    /// Client «Desktop app»: ID и secret берутся из окружения процесса, иначе
    /// вшиваются при сборке (`MANGADL_GOOGLE_CLIENT_ID`/`_SECRET`). Secret
    /// desktop-клиента по документации Google не секрет, но в репозитории его нет.
    pub fn from_env() -> Option<OAuthClient> {
        let client_id = env_or_build(
            "MANGADL_GOOGLE_CLIENT_ID",
            option_env!("MANGADL_GOOGLE_CLIENT_ID"),
        )?;
        let client_secret = env_or_build(
            "MANGADL_GOOGLE_CLIENT_SECRET",
            option_env!("MANGADL_GOOGLE_CLIENT_SECRET"),
        )
        .unwrap_or_default();
        Some(OAuthClient {
            client_id,
            client_secret,
            auth_url: GOOGLE_AUTH.into(),
            token_url: GOOGLE_TOKEN.into(),
        })
    }
}

pub struct Pkce {
    pub verifier: String,
    pub challenge: String,
}

fn b64(bytes: &[u8]) -> String {
    base64::engine::general_purpose::URL_SAFE_NO_PAD.encode(bytes)
}

pub fn pkce() -> Pkce {
    let verifier = b64(&rand::random::<[u8; 32]>());
    let challenge = b64(&Sha256::digest(verifier.as_bytes()));
    Pkce {
        verifier,
        challenge,
    }
}

/// Ждёт один GET на loopback, отвечает страницей «можно вернуться» и
/// достаёт `code`/`state` из строки запроса.
async fn wait_redirect(listener: tokio::net::TcpListener) -> Result<(String, String), String> {
    let (mut sock, _) = listener.accept().await.map_err(|e| e.to_string())?;
    let mut buf = vec![0u8; 8192];
    let n = sock.read(&mut buf).await.map_err(|e| e.to_string())?;
    let head = String::from_utf8_lossy(&buf[..n]);
    let path = head.split_whitespace().nth(1).unwrap_or("/");
    let url = url::Url::parse(&format!("http://127.0.0.1{path}")).map_err(|e| e.to_string())?;
    let q: HashMap<String, String> = url.query_pairs().into_owned().collect();
    let resp = format!(
        "HTTP/1.1 200 OK\r\ncontent-type: text/html; charset=utf-8\r\n\
         content-length: {}\r\nconnection: close\r\n\r\n{DONE_PAGE}",
        DONE_PAGE.len()
    );
    let _ = sock.write_all(resp.as_bytes()).await;
    if let Some(err) = q.get("error") {
        return Err(format!("Google отказал во входе: {err}"));
    }
    let code = q.get("code").cloned().ok_or("нет code в ответе Google")?;
    Ok((code, q.get("state").cloned().unwrap_or_default()))
}

fn auth_url(client: &OAuthClient, redirect: &str, p: &Pkce, state: &str) -> Result<String, String> {
    let mut url = url::Url::parse(&client.auth_url).map_err(|e| e.to_string())?;
    url.query_pairs_mut()
        .append_pair("client_id", &client.client_id)
        .append_pair("redirect_uri", redirect)
        .append_pair("response_type", "code")
        .append_pair("scope", "openid email profile")
        .append_pair("code_challenge", &p.challenge)
        .append_pair("code_challenge_method", "S256")
        .append_pair("state", state)
        .append_pair("prompt", "select_account");
    Ok(url.into())
}

/// Весь сценарий входа: возвращает id_token Google. `open` открывает URL в
/// системном браузере; `cancel` прерывает ожидание. Таймаут — 5 минут.
pub async fn login_flow(
    client: &OAuthClient,
    open: impl FnOnce(&str) -> Result<(), String>,
    cancel: tokio::sync::oneshot::Receiver<()>,
) -> Result<String, String> {
    let listener = tokio::net::TcpListener::bind("127.0.0.1:0")
        .await
        .map_err(|e| e.to_string())?;
    let port = listener.local_addr().map_err(|e| e.to_string())?.port();
    let redirect = format!("http://127.0.0.1:{port}");
    let p = pkce();
    let state = b64(&rand::random::<[u8; 16]>());
    open(&auth_url(client, &redirect, &p, &state)?)?;
    let (code, got_state) = tokio::select! {
        r = tokio::time::timeout(TIMEOUT, wait_redirect(listener)) => {
            r.map_err(|_| "время входа истекло (5 минут)".to_string())??
        }
        _ = cancel => return Err("вход отменён".into()),
    };
    if got_state != state {
        return Err("ответ Google не прошёл проверку state".into());
    }
    let form = [
        ("code", code.as_str()),
        ("client_id", &client.client_id),
        ("client_secret", &client.client_secret),
        ("redirect_uri", &redirect),
        ("grant_type", "authorization_code"),
        ("code_verifier", &p.verifier),
    ];
    let resp = mangadl_core::http::client_builder()
        .build()
        .map_err(|e| e.to_string())?
        .post(&client.token_url)
        .form(&form)
        .send()
        .await
        .map_err(|e| format!("нет связи с Google: {e}"))?;
    let body: serde_json::Value = resp.json().await.map_err(|e| e.to_string())?;
    body.get("id_token")
        .and_then(|v| v.as_str())
        .map(String::from)
        .ok_or_else(|| format!("Google не выдал id_token: {}", body["error"]))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn query(url: &str) -> HashMap<String, String> {
        url::Url::parse(url)
            .unwrap()
            .query_pairs()
            .into_owned()
            .collect()
    }

    /// «Браузер»: GET на redirect_uri с кодом и state (свой или подменённый).
    fn browser(state: Option<&'static str>) -> impl FnOnce(&str) -> Result<(), String> {
        move |url| {
            let q = query(url);
            assert_eq!(q["code_challenge_method"], "S256");
            let st = state
                .map(String::from)
                .unwrap_or_else(|| q["state"].clone());
            let redirect = format!("{}?code=CODE42&state={st}", q["redirect_uri"]);
            tokio::spawn(async move {
                let _ = reqwest::get(redirect).await;
            });
            Ok(())
        }
    }

    fn client(token_url: String) -> OAuthClient {
        OAuthClient {
            client_id: "cid".into(),
            client_secret: "sec".into(),
            auth_url: "https://example.invalid/auth".into(),
            token_url,
        }
    }

    #[tokio::test]
    async fn loopback_flow_exchanges_code_with_pkce() {
        use wiremock::matchers::{body_string_contains, method};
        use wiremock::{Mock, MockServer, ResponseTemplate};
        let google = MockServer::start().await;
        Mock::given(method("POST"))
            .and(body_string_contains("code=CODE42"))
            .and(body_string_contains("code_verifier="))
            .respond_with(
                ResponseTemplate::new(200).set_body_json(serde_json::json!({"id_token": "IDT"})),
            )
            .mount(&google)
            .await;
        let (_tx, rx) = tokio::sync::oneshot::channel();
        let c = client(format!("{}/token", google.uri()));
        assert_eq!(login_flow(&c, browser(None), rx).await.unwrap(), "IDT");
    }

    #[tokio::test]
    async fn forged_state_is_rejected() {
        let (_tx, rx) = tokio::sync::oneshot::channel();
        let c = client("http://127.0.0.1:9/token".into());
        let e = login_flow(&c, browser(Some("forged")), rx)
            .await
            .unwrap_err();
        assert!(e.contains("state"), "{e}");
    }

    #[tokio::test]
    async fn cancel_stops_waiting() {
        let (tx, rx) = tokio::sync::oneshot::channel();
        let c = client("http://127.0.0.1:9/token".into());
        let open = move |_: &str| {
            let _ = tx.send(());
            Ok(())
        };
        assert_eq!(login_flow(&c, open, rx).await.unwrap_err(), "вход отменён");
    }

    #[test]
    fn pkce_challenge_is_sha256_of_verifier() {
        let p = pkce();
        assert_eq!(p.challenge, b64(&Sha256::digest(p.verifier.as_bytes())));
        assert!(p.verifier.len() >= 43, "RFC 7636: 43–128 символов");
    }
}
