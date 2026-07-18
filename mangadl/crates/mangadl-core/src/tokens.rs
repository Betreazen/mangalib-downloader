//! Хранилище токенов источников — порт `mangalib_dl/sources/token_store.py`.
//! {source_id: bearer} в `~/.mangalib_downloader/tokens.json` — тот же файл,
//! что у Python-версии (переезд без перелогина). Только dev-удобство; в проде
//! предполагается мастер-аккаунт на сайт (SITES.md).

use std::collections::HashMap;
use std::path::{Path, PathBuf};

use serde_json::Value;

/// Конфиг-папка — как CONFIG_DIR в storage.py.
pub fn config_dir() -> Option<PathBuf> {
    directories::BaseDirs::new().map(|b| b.home_dir().join(".mangalib_downloader"))
}

fn tokens_path() -> Option<PathBuf> {
    config_dir().map(|d| d.join("tokens.json"))
}

/// Битый/отсутствующий файл -> пусто (как в Python); не-строки отфильтрованы.
pub fn load_tokens_from(path: &Path) -> HashMap<String, String> {
    let Ok(text) = std::fs::read_to_string(path) else {
        return HashMap::new();
    };
    let Ok(v) = serde_json::from_str::<Value>(&text) else {
        return HashMap::new();
    };
    v.as_object()
        .map(|o| {
            o.iter()
                .filter_map(|(k, v)| match v {
                    Value::String(s) if !s.is_empty() => Some((k.clone(), s.clone())),
                    _ => None,
                })
                .collect()
        })
        .unwrap_or_default()
}

pub fn load_tokens() -> HashMap<String, String> {
    tokens_path()
        .map(|p| load_tokens_from(&p))
        .unwrap_or_default()
}

fn write_tokens(path: &Path, tokens: &HashMap<String, String>) -> std::io::Result<()> {
    if let Some(dir) = path.parent() {
        std::fs::create_dir_all(dir)?;
    }
    let text = serde_json::to_string_pretty(tokens).expect("HashMap<String,String> сериализуем");
    std::fs::write(path, text)
}

pub fn save_token_to(path: &Path, source_id: &str, token: &str) -> std::io::Result<()> {
    let mut tokens = load_tokens_from(path);
    tokens.insert(source_id.to_string(), token.trim().to_string());
    write_tokens(path, &tokens)
}

pub fn save_token(source_id: &str, token: &str) -> std::io::Result<()> {
    let Some(path) = tokens_path() else {
        return Err(std::io::Error::other("нет домашней папки"));
    };
    save_token_to(&path, source_id, token)
}

pub fn clear_token_in(path: &Path, source_id: &str) -> std::io::Result<()> {
    let mut tokens = load_tokens_from(path);
    tokens.remove(source_id);
    write_tokens(path, &tokens)
}

pub fn clear_token(source_id: &str) -> std::io::Result<()> {
    let Some(path) = tokens_path() else {
        return Err(std::io::Error::other("нет домашней папки"));
    };
    clear_token_in(&path, source_id)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn roundtrip_and_dirty_data() {
        let dir = tempfile::tempdir().expect("tempdir");
        let path = dir.path().join("tokens.json");
        assert!(load_tokens_from(&path).is_empty());

        save_token_to(&path, "mangalib", "  tok123  ").expect("сохранено");
        let tokens = load_tokens_from(&path);
        assert_eq!(tokens.get("mangalib").map(String::as_str), Some("tok123"));

        // Не-строки и пустые значения отфильтровываются, битый JSON -> пусто.
        std::fs::write(&path, r#"{"a": "x", "b": 5, "c": ""}"#).expect("записано");
        let tokens = load_tokens_from(&path);
        assert_eq!(tokens.len(), 1);
        std::fs::write(&path, "не json").expect("записано");
        assert!(load_tokens_from(&path).is_empty());

        save_token_to(&path, "a", "x").expect("сохранено");
        clear_token_in(&path, "a").expect("очищено");
        assert!(load_tokens_from(&path).is_empty());
    }
}
