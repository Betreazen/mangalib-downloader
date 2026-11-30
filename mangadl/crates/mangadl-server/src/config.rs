//! Конфиг из ENV (спека §12). Без client_id или ключа сервер не стартует.
use base64::Engine;

/// Запросов на сессию в минуту по умолчанию. 60 не хватало клиенту во время
/// скачки (синк каждые ~2 с + экраны) — D65.
pub const DEFAULT_RATE_PER_MIN: u32 = 300;

#[derive(Clone, Debug)]
pub struct Config {
    pub db_path: String,
    pub bind: String,
    /// Допустимые `aud` id_token: Desktop + Web client ID (спека §16, S5).
    pub google_client_ids: Vec<String>,
    pub token_key: [u8; 32],
    /// Минимум по умолчанию; `admin min-client` пишет поверх в server_meta.
    pub min_client: String,
    /// Лимит запросов на сессию в минуту (`DEFAULT_RATE_PER_MIN`); симулятору — больше.
    pub rate_per_min: u32,
}

fn var(k: &str) -> Option<String> {
    std::env::var(k).ok().filter(|v| !v.is_empty())
}

impl Config {
    pub fn from_env() -> Result<Config, String> {
        let mut missing = Vec::new();
        let client_ids: Vec<String> = var("MANGADL_GOOGLE_CLIENT_IDS")
            .or_else(|| var("MANGADL_GOOGLE_CLIENT_ID"))
            .map(|v| {
                v.split(',')
                    .map(|s| s.trim().to_string())
                    .filter(|s| !s.is_empty())
                    .collect()
            })
            .unwrap_or_default();
        if client_ids.is_empty() {
            missing.push(
                "MANGADL_GOOGLE_CLIENT_IDS (Client ID Google OAuth через запятую: Desktop, Web)",
            );
        }
        let key = var("MANGADL_TOKEN_KEY").and_then(|k| decode_key(&k));
        if key.is_none() {
            missing.push("MANGADL_TOKEN_KEY (32 байта в base64: mangadl-server admin gen-key)");
        }
        if !missing.is_empty() {
            return Err(format!(
                "не хватает переменных окружения: {}",
                missing.join(", ")
            ));
        }
        Ok(Config {
            db_path: db_path(),
            bind: var("MANGADL_BIND").unwrap_or_else(|| "127.0.0.1:8787".into()),
            google_client_ids: client_ids,
            token_key: key.unwrap_or_default(),
            min_client: var("MANGADL_MIN_CLIENT").unwrap_or_else(|| "0.0.0".into()),
            rate_per_min: var("MANGADL_RATE_PER_MIN")
                .and_then(|v| v.parse().ok())
                .unwrap_or(DEFAULT_RATE_PER_MIN),
        })
    }

    pub fn test() -> Config {
        Config {
            db_path: ":memory:".into(),
            bind: "127.0.0.1:0".into(),
            google_client_ids: vec!["test-client".into(), "test-web-client".into()],
            token_key: [7; 32],
            min_client: "0.0.0".into(),
            rate_per_min: DEFAULT_RATE_PER_MIN,
        }
    }
}

/// Путь БД: `MANGADL_DB` или `mangadl.db` в текущей папке (serve, admin, backup).
pub fn db_path() -> String {
    var("MANGADL_DB").unwrap_or_else(|| "mangadl.db".into())
}

pub fn decode_key(b64: &str) -> Option<[u8; 32]> {
    base64::engine::general_purpose::STANDARD
        .decode(b64.trim())
        .ok()?
        .try_into()
        .ok()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn key_must_be_32_bytes() {
        let enc = |n: usize| base64::engine::general_purpose::STANDARD.encode(vec![1u8; n]);
        assert!(decode_key(&enc(32)).is_some());
        assert!(decode_key(&enc(31)).is_none());
        assert!(decode_key("не base64").is_none());
    }
}
