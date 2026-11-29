//! Хранилище токенов источников — порт `mangalib_dl/sources/token_store.py`.
//! {source_id: bearer} в `~/.mangalib_downloader/tokens.json` — тот же файл,
//! что у Python-версии (переезд без перелогина). Только dev-удобство; в проде
//! предполагается мастер-аккаунт на сайт (SITES.md).

use std::collections::HashMap;
use std::path::{Path, PathBuf};

use serde_json::Value;

/// Каталог конфига, заданный оболочкой (см. [`set_config_dir`]).
static CONFIG_DIR: std::sync::OnceLock<PathBuf> = std::sync::OnceLock::new();

/// Задать каталог конфига извне. Нужен на **Android**: `directories` эту
/// платформу не знает и отдаёт `None`, а `HOME` у процесса приложения не задан
/// (виден только в adb-шелле) — из-за этого путь к `tokens.json` не вычислялся
/// вовсе и любое сохранение падало с «нет домашней папки»: не работали ни
/// ручная вставка токена, ни перенос логинов. Оболочка Tauri передаёт сюда
/// app-config-dir; ядро остаётся платформонезависимым — тот же приём, что и с
/// `bridge::set_global`. На desktop не вызывается: путь остаётся прежним
/// (`~/.mangalib_downloader`, общий с Python-версией).
pub fn set_config_dir(dir: PathBuf) {
    let _ = CONFIG_DIR.set(dir);
}

/// Изолированный корень данных: env `MANGADL_HOME` (E2E-стенд, tools/e2e).
/// Заданный — все папки приложения уходят под него: конфиг `<home>/config`,
/// данные `<home>/app-data`, вывод по умолчанию `<home>/MangaDL`, лог.
pub fn home_override() -> Option<PathBuf> {
    std::env::var_os("MANGADL_HOME")
        .filter(|v| !v.is_empty())
        .map(PathBuf::from)
}

/// Конфиг-папка — как CONFIG_DIR в storage.py.
pub fn config_dir() -> Option<PathBuf> {
    if let Some(home) = home_override() {
        return Some(home.join("config"));
    }
    if let Some(dir) = CONFIG_DIR.get() {
        return Some(dir.clone());
    }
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
    // Атомарно (tmp+rename): обрыв записи не должен терять все логины разом.
    crate::library::write_atomic(path, text.as_bytes())?;
    // Токены лежат плейнтекстом — хотя бы права «только владелец» (unix;
    // на Windows ACL наследуется от профиля). Сбой прав не рушит сохранение.
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        if let Err(e) = std::fs::set_permissions(path, std::fs::Permissions::from_mode(0o600)) {
            tracing::warn!(error = %e, "не ужесточить права tokens.json");
        }
    }
    Ok(())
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

/// Метка строки переноса логинов; цифра в конце — версия формата.
/// По ней же отличаем строку переноса от случайно вставленного текста.
pub const TRANSFER_PREFIX: &str = "MDLKEYS1:";

/// Собрать все логины в одну строку для переноса на другое устройство.
///
/// Почему строка, а не файл экспорта библиотеки: `state_export`/`state_import`
/// закрыты `cfg(desktop)` — на Android диалог отдаёт SAF-URI без пути ФС, и
/// импортировать файл телефон не умеет. Строку же можно передать любым
/// способом и вставить в поле, а `save_token` на Android работает.
///
/// Base64 здесь не защита, а транспорт: JSON с токенами переживает перенос
/// через мессенджеры и не ломается о переводы строк.
pub fn export_blob_from(path: &Path) -> String {
    use base64::Engine as _;
    let tokens = load_tokens_from(path);
    let json = serde_json::to_string(&tokens).expect("HashMap<String,String> сериализуем");
    format!(
        "{TRANSFER_PREFIX}{}",
        base64::engine::general_purpose::STANDARD.encode(json)
    )
}

pub fn export_blob() -> String {
    tokens_path()
        .map(|p| export_blob_from(&p))
        .unwrap_or_else(|| format!("{TRANSFER_PREFIX}e30=")) // {} — пусто
}

/// Разобрать строку переноса и влить логины в хранилище: значения из строки
/// перекрывают одноимённые, остальные остаются. Возвращает число перенесённых.
pub fn import_blob_to(path: &Path, blob: &str) -> Result<usize, String> {
    use base64::Engine as _;
    // Пробелы и переводы строк добавляют мессенджеры — чистим сами.
    let body: String = blob.split_whitespace().collect();
    let body = body
        .strip_prefix(TRANSFER_PREFIX)
        .ok_or_else(|| format!("это не строка переноса логинов (нет метки {TRANSFER_PREFIX})"))?;
    let raw = base64::engine::general_purpose::STANDARD
        .decode(body)
        .map_err(|_| "строка переноса повреждена".to_string())?;
    let text = String::from_utf8(raw).map_err(|_| "строка переноса повреждена".to_string())?;
    let incoming: HashMap<String, String> =
        serde_json::from_str(&text).map_err(|_| "строка переноса повреждена".to_string())?;

    let mut tokens = load_tokens_from(path);
    let mut n = 0;
    for (id, token) in incoming {
        if id.is_empty() || token.trim().is_empty() {
            continue;
        }
        tokens.insert(id, token.trim().to_string());
        n += 1;
    }
    write_tokens(path, &tokens).map_err(|e| e.to_string())?;
    Ok(n)
}

pub fn import_blob(blob: &str) -> Result<usize, String> {
    let path = tokens_path().ok_or_else(|| "нет домашней папки".to_string())?;
    import_blob_to(&path, blob)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn transfer_blob_roundtrip_merges_and_keeps_others() {
        let src = tempfile::tempdir().expect("tempdir");
        let src_path = src.path().join("tokens.json");
        save_token_to(&src_path, "mangalib", "Bearer aaa").expect("сохранено");
        save_token_to(&src_path, "remanga", "Cookie: sid=bbb").expect("сохранено");

        let blob = export_blob_from(&src_path);
        assert!(blob.starts_with(TRANSFER_PREFIX));

        // На другом устройстве уже был свой логин — он не должен пропасть.
        let dst = tempfile::tempdir().expect("tempdir");
        let dst_path = dst.path().join("tokens.json");
        save_token_to(&dst_path, "senkuro", "Bearer keep").expect("сохранено");

        assert_eq!(import_blob_to(&dst_path, &blob), Ok(2));
        let got = load_tokens_from(&dst_path);
        assert_eq!(got.get("mangalib").map(String::as_str), Some("Bearer aaa"));
        assert_eq!(got.get("senkuro").map(String::as_str), Some("Bearer keep"));
        assert_eq!(got.len(), 3);
    }

    #[test]
    fn transfer_blob_survives_line_breaks_from_messengers() {
        let dir = tempfile::tempdir().expect("tempdir");
        let path = dir.path().join("tokens.json");
        save_token_to(&path, "mangalib", "Bearer aaa").expect("сохранено");
        let blob = export_blob_from(&path);
        let mangled = format!("  {}\n{}  \n", &blob[..12], &blob[12..]);

        let dst = tempfile::tempdir().expect("tempdir");
        assert_eq!(
            import_blob_to(&dst.path().join("tokens.json"), &mangled),
            Ok(1)
        );
    }

    #[test]
    fn transfer_blob_rejects_foreign_text() {
        let dir = tempfile::tempdir().expect("tempdir");
        let path = dir.path().join("tokens.json");
        assert!(import_blob_to(&path, "просто текст").is_err());
        assert!(import_blob_to(&path, "MDLKEYS1:не-base64!!!").is_err());
        // Чужой файл не создаётся и не портится от неудачного импорта.
        assert!(!path.exists());
    }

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
