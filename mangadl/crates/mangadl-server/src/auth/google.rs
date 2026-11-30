//! Проверка id_token Google (спека §7.4): подпись по JWKS, `aud` из списка
//! client ID, `iss`, `exp`, `email_verified`, необязательный `nonce` (S5).
//! В тестах ключи статические (`Jwks::Static`), без сети.
use std::sync::Mutex;
use std::time::{Duration, Instant};

use axum::http::StatusCode;
use jsonwebtoken::{decode, decode_header, jwk::JwkSet, Algorithm, DecodingKey, Validation};
use serde::Deserialize;

use crate::error::ApiError;

const GOOGLE_JWKS: &str = "https://www.googleapis.com/oauth2/v3/certs";

pub enum Jwks {
    Remote { url: String },
    Static(Vec<(String, DecodingKey)>),
}

impl Jwks {
    pub fn test_static(kid: &str, pub_pem: &str) -> Jwks {
        let key = DecodingKey::from_rsa_pem(pub_pem.as_bytes()).expect("тестовый pem");
        Jwks::Static(vec![(kid.into(), key)])
    }
}

#[derive(Debug, Deserialize)]
pub struct GoogleClaims {
    pub sub: String,
    pub email: String,
    #[serde(default)]
    pub email_verified: bool,
    #[serde(default)]
    pub nonce: Option<String>,
}

pub struct GoogleVerifier {
    pub client_ids: Vec<String>,
    pub jwks: Jwks,
    cache: Mutex<Option<(Instant, JwkSet)>>,
}

fn bad_token() -> ApiError {
    ApiError::new(
        StatusCode::UNAUTHORIZED,
        "bad_id_token",
        "не удалось проверить вход через Google",
    )
}

impl GoogleVerifier {
    pub fn new(client_ids: &[String], jwks: Jwks) -> Self {
        Self {
            client_ids: client_ids.to_vec(),
            jwks,
            cache: Mutex::new(None),
        }
    }

    pub fn google(client_ids: &[String]) -> Self {
        Self::new(
            client_ids,
            Jwks::Remote {
                url: GOOGLE_JWKS.into(),
            },
        )
    }

    async fn remote_set(&self, url: &str) -> Result<JwkSet, ApiError> {
        let cached = self.cache.lock().unwrap_or_else(|p| p.into_inner()).clone();
        if let Some((until, set)) = cached {
            if until > Instant::now() {
                return Ok(set);
            }
        }
        let resp = reqwest::get(url).await.map_err(ApiError::internal)?;
        let ttl = max_age(resp.headers()).unwrap_or(Duration::from_secs(3600));
        let set: JwkSet = resp.json().await.map_err(ApiError::internal)?;
        *self.cache.lock().unwrap_or_else(|p| p.into_inner()) =
            Some((Instant::now() + ttl, set.clone()));
        Ok(set)
    }

    async fn key(&self, kid: &str) -> Result<DecodingKey, ApiError> {
        match &self.jwks {
            Jwks::Static(keys) => keys
                .iter()
                .find(|(k, _)| k == kid)
                .map(|(_, d)| d.clone())
                .ok_or_else(bad_token),
            Jwks::Remote { url } => {
                let set = self.remote_set(url).await?;
                let jwk = set.find(kid).ok_or_else(bad_token)?;
                DecodingKey::from_jwk(jwk).map_err(|_| bad_token())
            }
        }
    }

    /// `nonce` из запроса (Android, S5): если задан, claim обязан совпасть.
    pub async fn verify(
        &self,
        id_token: &str,
        nonce: Option<&str>,
    ) -> Result<GoogleClaims, ApiError> {
        let kid = decode_header(id_token)
            .ok()
            .and_then(|h| h.kid)
            .ok_or_else(bad_token)?;
        let key = self.key(&kid).await?;
        let mut v = Validation::new(Algorithm::RS256);
        v.set_audience(&self.client_ids);
        v.set_issuer(&["https://accounts.google.com", "accounts.google.com"]);
        let claims = decode::<GoogleClaims>(id_token, &key, &v)
            .map_err(|_| bad_token())?
            .claims;
        if !claims.email_verified {
            return Err(bad_token());
        }
        if nonce.is_some() && claims.nonce.as_deref() != nonce {
            return Err(bad_token());
        }
        Ok(claims)
    }
}

fn max_age(h: &reqwest::header::HeaderMap) -> Option<Duration> {
    let cc = h.get(reqwest::header::CACHE_CONTROL)?.to_str().ok()?;
    cc.split(',')
        .find_map(|p| p.trim().strip_prefix("max-age=")?.parse().ok())
        .map(Duration::from_secs)
}
