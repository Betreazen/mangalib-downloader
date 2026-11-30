//! Импорт v2 (D13, D22, спека §9): `Library/*/state.json`, `tokens.json` v2,
//! настройки из localStorage фронта. Всё ложится через `merge_in` с исходным
//! временем, поэтому повторный импорт ничего не меняет. `state.json` не
//! трогается: к нему можно откатиться.
use std::path::Path;

use mangadl_core::library::{ExportEntry, ExportFile, Library};
pub use mangadl_sync::ipc::V2Summary;
use mangadl_sync::title::{state_to_records, title_value};
use mangadl_sync::{Kind, Record, SYNCED_SETTINGS};
use serde_json::{json, Value};

use crate::{Account, AccountError};

fn synced(settings: Option<&Value>) -> Vec<(String, Value)> {
    settings
        .and_then(Value::as_object)
        .map(|o| {
            o.iter()
                .filter(|(k, _)| SYNCED_SETTINGS.contains(&k.as_str()))
                .map(|(k, v)| (k.clone(), v.clone()))
                .collect()
        })
        .unwrap_or_default()
}

/// Счётчики по тайтлам; логины, сайты и даты дописывает вызывающий.
fn summary(entries: &[ExportEntry], lib: &Library) -> V2Summary {
    V2Summary {
        titles: entries.len(),
        read: entries.iter().map(|e| e.state.read.len()).sum(),
        bookmarks: entries.iter().map(|e| e.state.bookmarks.len()).sum(),
        tracked: entries
            .iter()
            .filter(|e| e.state.tracked.as_ref().is_some_and(|t| t.value))
            .count(),
        path: lib.root().display().to_string(),
        ..V2Summary::default()
    }
}

/// Последний запуск v2: самый свежий state.json в Library/ или tokens.json.
fn last_used_ms(lib: &Library, tokens_path: &Path) -> Option<i64> {
    let states = std::fs::read_dir(lib.root())
        .into_iter()
        .flatten()
        .flatten()
        .map(|e| e.path().join(mangadl_core::library::STATE_FILE));
    states
        .chain(std::iter::once(tokens_path.to_path_buf()))
        .map(|p| mtime_ms(&p))
        .filter(|&t| t > 0)
        .max()
}

/// Сводка для онбординга. Пишет только uid в manga.json тайтлов v2 (то же
/// делает первый запуск v3) — без uid тайтл не связать с аккаунтом.
pub fn scan(lib: &Library, tokens_path: &Path, settings: Option<&Value>) -> V2Summary {
    if let Err(e) = lib.ensure_uids() {
        tracing::warn!(error = %e, "uid для тайтлов v2 не выданы");
    }
    let file = lib.export();
    let tokens = mangadl_core::tokens::load_tokens_from(tokens_path);
    let mut sites: Vec<String> = tokens.into_keys().collect();
    sites.sort();
    V2Summary {
        logins: sites.len(),
        sites,
        settings: synced(settings).len(),
        last_used_ms: last_used_ms(lib, tokens_path),
        ..summary(&file.titles, lib)
    }
}

fn rec(acc: &Account, kind: Kind, scope: &str, key: &str, value: Value, t: i64) -> Record {
    Record {
        kind,
        scope: scope.into(),
        key: key.into(),
        value: Some(value),
        updated_at: t,
        device: acc.device_id().into(),
    }
}

fn put_entries(acc: &Account, entries: &[ExportEntry]) -> Result<(), AccountError> {
    for e in entries.iter().filter(|e| !e.manga.uid.is_empty()) {
        // Время 0: любая правка v3 новее; сервер по этой записи склеит дубли.
        let title = rec(acc, Kind::Title, &e.manga.uid, "", title_value(&e.manga), 0);
        acc.merge_in(&title, true)?;
        for r in state_to_records(&e.manga.uid, &e.state, acc.device_id()) {
            acc.merge_in(&r, true)?;
        }
    }
    Ok(())
}

fn mtime_ms(path: &Path) -> i64 {
    std::fs::metadata(path)
        .and_then(|m| m.modified())
        .ok()
        .and_then(|t| t.duration_since(std::time::UNIX_EPOCH).ok())
        .map_or(0, |d| d.as_millis() as i64)
}

pub fn apply(
    acc: &Account,
    lib: &Library,
    tokens_path: &Path,
    settings: Option<&Value>,
) -> Result<V2Summary, AccountError> {
    lib.ensure_uids()?;
    let file = lib.export();
    put_entries(acc, &file.titles)?;
    let tokens = mangadl_core::tokens::load_tokens_from(tokens_path);
    let t = mtime_ms(tokens_path);
    for (sid, tok) in &tokens {
        // Ротирующаяся сессия (ReadManga) — вход только этого устройства, не в синк.
        // Свой вход уже есть — не затираем его старым (возможно, сожжённым) jar v2.
        if mangadl_core::session_jar::device_local(sid) {
            if acc.token_origin(sid)? != mangadl_sync::ipc::TokenOrigin::Personal {
                acc.save_site_token(sid, tok)?;
            }
            continue;
        }
        let r = rec(acc, Kind::SiteToken, "", sid, json!({"token": tok}), t);
        acc.merge_in(&r, true)?;
    }
    let st = synced(settings);
    for (k, v) in &st {
        acc.merge_in(&rec(acc, Kind::Setting, "", k, v.clone(), 0), true)?;
    }
    let mut sites: Vec<String> = tokens.into_keys().collect();
    sites.sort();
    Ok(V2Summary {
        logins: sites.len(),
        sites,
        settings: st.len(),
        last_used_ms: last_used_ms(lib, tokens_path),
        ..summary(&file.titles, lib)
    })
}

/// Старый файл экспорта `mangadl-state.json`: тайтлы заводятся заглушками в
/// Library (как в v2 `import`). Тайтл без `sources` пропускается — без
/// идентичности его не к чему привязать.
pub fn apply_export_file(
    acc: &Account,
    lib: &Library,
    file: &ExportFile,
) -> Result<V2Summary, AccountError> {
    let mut entries = Vec::new();
    for e in &file.titles {
        let m = &e.manga;
        for (sid, mid) in &m.sources {
            lib.ensure_title(&m.title, sid, mid, &m.cover_url, m.adult)?;
        }
        if let Some(manga) = lib.read_meta(&m.title) {
            entries.push(ExportEntry {
                manga,
                state: e.state.clone(),
            });
        }
    }
    put_entries(acc, &entries)?;
    Ok(summary(&entries, lib))
}
