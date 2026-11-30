//! Вход через Google (тестовый RSA + статический JWKS), logout, ник.
use mangadl_server::testkit::{mint_id_token, TestServer};
use serde_json::json;

fn claims(email: &str, aud: &str, exp: i64) -> serde_json::Value {
    json!({"iss": "https://accounts.google.com", "aud": aud, "sub": format!("sub-{email}"),
           "email": email, "email_verified": true, "exp": exp, "iat": exp - 3600})
}

fn far() -> i64 {
    chrono::Utc::now().timestamp() + 3600
}

async fn login_body(srv: &TestServer, body: serde_json::Value) -> reqwest::Response {
    reqwest::Client::new()
        .post(format!("{}/v1/auth/google", srv.base))
        .header(mangadl_sync::VERSION_HEADER, "99.0.0")
        .json(&body)
        .send()
        .await
        .unwrap()
}

async fn login(srv: &TestServer, token: &str) -> reqwest::Response {
    login_body(
        srv,
        json!({"id_token": token, "device": {"name": "ПК", "platform": "windows"}}),
    )
    .await
}

fn allow(srv: &TestServer, email: &str) {
    mangadl_server::admin::allow(&srv.state.db.lock(), email).unwrap();
}

#[tokio::test]
async fn valid_token_of_allowed_email_logs_in() {
    let srv = TestServer::start().await;
    allow(&srv, "a@x.io");
    let r = login(
        &srv,
        &mint_id_token(&claims("a@x.io", "test-client", far())),
    )
    .await;
    assert_eq!(r.status(), 200);
    let a: mangadl_sync::AuthResponse = r.json().await.unwrap();
    assert!(a.user.nick.is_none());
    let me: mangadl_sync::Me = srv
        .client(&a.session)
        .get("/v1/me")
        .await
        .json()
        .await
        .unwrap();
    assert_eq!(me.email, "a@x.io");
    let r = login(
        &srv,
        &mint_id_token(&claims("a@x.io", "test-client", far())),
    )
    .await;
    let b: mangadl_sync::AuthResponse = r.json().await.unwrap();
    assert_eq!(a.user.id, b.user.id, "тот же sub — тот же пользователь");
    assert_ne!(
        a.device_id, b.device_id,
        "без install_id — новое устройство"
    );
}

#[tokio::test]
async fn foreign_aud_expired_and_not_allowed_are_rejected() {
    let srv = TestServer::start().await;
    allow(&srv, "a@x.io");
    let other_aud = login(&srv, &mint_id_token(&claims("a@x.io", "other", far()))).await;
    assert_eq!(other_aud.status(), 401);
    let expired = login(&srv, &mint_id_token(&claims("a@x.io", "test-client", 1000))).await;
    assert_eq!(expired.status(), 401);
    let r = login(
        &srv,
        &mint_id_token(&claims("b@x.io", "test-client", far())),
    )
    .await;
    assert_eq!(r.status(), 403);
    let e: mangadl_sync::ErrorBody = r.json().await.unwrap();
    assert_eq!(e.error, "not_allowed");
}

#[tokio::test]
async fn unverified_email_rejected() {
    let srv = TestServer::start().await;
    allow(&srv, "a@x.io");
    let mut c = claims("a@x.io", "test-client", far());
    c["email_verified"] = json!(false);
    assert_eq!(login(&srv, &mint_id_token(&c)).await.status(), 401);
}

#[tokio::test]
async fn web_client_aud_and_nonce() {
    let srv = TestServer::start().await;
    allow(&srv, "a@x.io");
    let mut c = claims("a@x.io", "test-web-client", far());
    c["nonce"] = json!("n-1");
    let tok = mint_id_token(&c);
    let body = |nonce: Option<&str>| json!({"id_token": tok, "device": {"name": "Pixel", "platform": "android"}, "nonce": nonce});
    assert_eq!(
        login_body(&srv, body(Some("n-1"))).await.status(),
        200,
        "aud Web client"
    );
    assert_eq!(
        login_body(&srv, body(Some("other"))).await.status(),
        401,
        "nonce не совпал"
    );
    assert_eq!(
        login_body(&srv, body(None)).await.status(),
        200,
        "без nonce claim не сверяется"
    );
}

#[tokio::test]
async fn same_install_id_reuses_device_and_drops_old_session() {
    let srv = TestServer::start().await;
    allow(&srv, "a@x.io");
    let body = || {
        json!({"id_token": mint_id_token(&claims("a@x.io", "test-client", far())),
               "device": {"name": "ПК", "platform": "windows", "install_id": "inst-1"}})
    };
    let a: mangadl_sync::AuthResponse = login_body(&srv, body()).await.json().await.unwrap();
    let b: mangadl_sync::AuthResponse = login_body(&srv, body()).await.json().await.unwrap();
    assert_eq!(a.device_id, b.device_id);
    assert_eq!(
        srv.client(&a.session).get("/v1/me").await.status(),
        401,
        "старая сессия погашена"
    );
    assert_eq!(srv.client(&b.session).get("/v1/me").await.status(), 200);
    let n: i64 = srv
        .state
        .db
        .lock()
        .query_row("SELECT COUNT(*) FROM devices", [], |r| r.get(0))
        .unwrap();
    assert_eq!(n, 1);
}

#[tokio::test]
async fn dev_session_user_gets_google_sub_on_first_login() {
    let srv = TestServer::start().await;
    let dev = srv.session("a@x.io", "sim");
    let r = login(
        &srv,
        &mint_id_token(&claims("a@x.io", "test-client", far())),
    )
    .await;
    let a: mangadl_sync::AuthResponse = r.json().await.unwrap();
    assert_eq!(a.user.id, dev.user_id, "тот же пользователь по email");
}

#[tokio::test]
async fn logout_revokes_only_this_device() {
    let srv = TestServer::start().await;
    let a = srv.session("a@x.io", "pc");
    let b = srv.session("a@x.io", "laptop");
    let r = srv
        .client(&a.token)
        .post("/v1/auth/logout", &json!({}))
        .await;
    assert_eq!(r.status(), 204);
    assert_eq!(srv.client(&a.token).get("/v1/me").await.status(), 401);
    assert_eq!(srv.client(&b.token).get("/v1/me").await.status(), 200);
}

#[tokio::test]
async fn nick_rules_uniqueness_and_change() {
    let srv = TestServer::start().await;
    let a = srv.session("a@x.io", "pc");
    let b = srv.session("b@x.io", "pc");
    let (ca, cb) = (srv.client(&a.token), srv.client(&b.token));
    assert_eq!(
        ca.put("/v1/me/nick", &json!({"nick": "ab"})).await.status(),
        422
    );
    let r = ca.put("/v1/me/nick", &json!({"nick": "Луффи"})).await;
    assert_eq!(r.status(), 200);
    assert_eq!(
        r.json::<serde_json::Value>().await.unwrap()["nick"],
        "Луффи"
    );
    let taken = cb.put("/v1/me/nick", &json!({"nick": "луффи"})).await;
    assert_eq!(taken.status(), 409, "уникальность без учёта регистра");
    assert_eq!(
        ca.put("/v1/me/nick", &json!({"nick": "ЛУФФИ"}))
            .await
            .status(),
        200
    );
    assert_eq!(
        ca.put("/v1/me/nick", &json!({"nick": "Зоро"}))
            .await
            .status(),
        200
    );
    let freed = cb.put("/v1/me/nick", &json!({"nick": "луффи"})).await;
    assert_eq!(freed.status(), 200, "старый ник освободился");
}

#[tokio::test]
async fn nick_available_checks_rules_case_and_own_nick() {
    let srv = TestServer::start().await;
    let a = srv.session("a@x.io", "pc");
    let b = srv.session("b@x.io", "pc");
    let (ca, cb) = (srv.client(&a.token), srv.client(&b.token));
    ca.put("/v1/me/nick", &json!({"nick": "Луффи"})).await;
    let taken = check(&cb, "ЛУФФИ").await;
    assert_eq!(
        (taken.available, taken.reason.as_deref()),
        (false, Some("nick_taken"))
    );
    assert!(check(&ca, "луффи").await.available, "свой ник — свободен");
    assert!(check(&cb, "Зоро").await.available);
    let bad = check(&cb, "ab").await;
    assert_eq!(
        (bad.available, bad.reason.as_deref()),
        (false, Some("bad_nick"))
    );
}

async fn check(
    c: &mangadl_server::testkit::TestClient,
    nick: &str,
) -> mangadl_sync::NickAvailability {
    let path = format!("/v1/nick/available?nick={}", urlencode(nick));
    c.get(&path).await.json().await.unwrap()
}

fn urlencode(s: &str) -> String {
    s.bytes().map(|b| format!("%{b:02X}")).collect()
}
