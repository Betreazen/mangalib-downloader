//! Тестовый стенд: in-process сервер на 127.0.0.1:0 + SQLite в памяти.
//! Ключ test_rsa.pem — ТОЛЬКО для тестов: подписывает фальшивые id_token,
//! секретом не является. Пользуются: тесты сервера, mangadl-account, модули S3/S4.
//!
//! ```ignore
//! let srv = TestServer::start_with_modules(|m| m.push(my_module::MODULE)).await;
//! let s = srv.session("a@x.io", "pc");
//! let r = srv.client(&s.token).get("/v1/devices").await;
//! ```
use std::net::SocketAddr;

use jsonwebtoken::{encode, Algorithm, EncodingKey, Header};
use serde_json::Value;

pub use crate::admin::Session;
use crate::auth::google::{GoogleVerifier, Jwks};
use crate::config::Config;
use crate::db::Db;
use crate::modules::{modules, Module};
use crate::state::AppState;

pub const TEST_KID: &str = "test-kid";
const PRIV: &str = include_str!("test_rsa.pem");
const PUB: &str = include_str!("test_rsa_pub.pem");

pub struct TestServer {
    pub base: String,
    pub state: AppState,
}

impl TestServer {
    pub async fn start() -> TestServer {
        Self::build(|_| {}, |_| {}).await
    }

    pub async fn start_with(cfg: impl FnOnce(&mut Config)) -> TestServer {
        Self::build(cfg, |_| {}).await
    }

    /// Свой модуль поверх модулей S1 (как его встроит `modules()`).
    pub async fn start_with_modules(m: impl FnOnce(&mut Vec<Module>)) -> TestServer {
        Self::build(|_| {}, m).await
    }

    pub async fn build(
        cfg: impl FnOnce(&mut Config),
        m: impl FnOnce(&mut Vec<Module>),
    ) -> TestServer {
        let mut config = Config::test();
        cfg(&mut config);
        let mut mods = modules();
        m(&mut mods);
        let google =
            GoogleVerifier::new(&config.google_client_ids, Jwks::test_static(TEST_KID, PUB));
        let db = Db::open_in_memory().expect("SQLite в памяти");
        let state = crate::build_state(config, db, google, &mods).expect("миграции");
        let app = crate::build_app(state.clone(), &mods);
        let listener = tokio::net::TcpListener::bind("127.0.0.1:0")
            .await
            .expect("bind 127.0.0.1:0");
        let addr = listener.local_addr().expect("адрес");
        tokio::spawn(async move {
            let svc = app.into_make_service_with_connect_info::<SocketAddr>();
            let _ = axum::serve(listener, svc).await;
        });
        TestServer {
            base: format!("http://{addr}"),
            state,
        }
    }

    pub fn set_now(&self, ms: i64) {
        self.state.clock.set(ms);
    }

    /// Пользователь (+allowlist) + устройство + сессия прямо в БД, без Google.
    pub fn session(&self, email: &str, device: &str) -> Session {
        let now = self.state.now_ms();
        let conn = self.state.db.lock();
        crate::admin::dev_session(&conn, email, device, now).expect("dev_session")
    }

    pub fn client(&self, token: &str) -> TestClient {
        TestClient {
            base: self.base.clone(),
            token: token.into(),
            version: "99.0.0".into(),
            http: reqwest::Client::new(),
        }
    }
}

/// HTTP-клиент тестов: Bearer + `X-MangaDL-Version` (по умолчанию 99.0.0).
pub struct TestClient {
    base: String,
    token: String,
    version: String,
    http: reqwest::Client,
}

impl TestClient {
    pub fn version(mut self, v: &str) -> Self {
        self.version = v.into();
        self
    }

    fn req(&self, m: reqwest::Method, path: &str) -> reqwest::RequestBuilder {
        self.http
            .request(m, format!("{}{}", self.base, path))
            .bearer_auth(&self.token)
            .header(mangadl_sync::VERSION_HEADER, &self.version)
    }

    pub async fn get(&self, path: &str) -> reqwest::Response {
        self.req(reqwest::Method::GET, path)
            .send()
            .await
            .expect("GET")
    }

    pub async fn post(&self, path: &str, body: &Value) -> reqwest::Response {
        self.req(reqwest::Method::POST, path)
            .json(body)
            .send()
            .await
            .expect("POST")
    }

    pub async fn put(&self, path: &str, body: &Value) -> reqwest::Response {
        self.req(reqwest::Method::PUT, path)
            .json(body)
            .send()
            .await
            .expect("PUT")
    }

    pub async fn delete(&self, path: &str) -> reqwest::Response {
        self.req(reqwest::Method::DELETE, path)
            .send()
            .await
            .expect("DELETE")
    }
}

/// id_token, подписанный тестовым ключом (claims — как у Google).
pub fn mint_id_token(claims: &Value) -> String {
    let mut h = Header::new(Algorithm::RS256);
    h.kid = Some(TEST_KID.into());
    let key = EncodingKey::from_rsa_pem(PRIV.as_bytes()).expect("тестовый ключ");
    encode(&h, claims, &key).expect("подпись")
}
