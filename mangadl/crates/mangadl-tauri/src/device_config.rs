//! Настройки устройства (S4): не синхронизируются (как папка вывода, S1 §3),
//! лежат в `device.json` рядом с конфигом приложения. Rust читает их там, где
//! фронт спрашивать поздно — в обработчике закрытия окна.

use std::path::{Path, PathBuf};
use std::sync::Mutex;

use serde::{Deserialize, Serialize};

pub const FILE: &str = "device.json";

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct DeviceConfig {
    /// Закрытие окна уводит в трей (по умолчанию вкл., D43).
    pub tray: bool,
    /// Подсказка «MangaDL работает в трее» уже показана.
    pub tray_hint_shown: bool,
    /// Версия, о которой уже уведомили (раздел 7: один раз на версию).
    pub update_notified: String,
}

impl Default for DeviceConfig {
    fn default() -> Self {
        Self {
            tray: true,
            tray_hint_shown: false,
            update_notified: String::new(),
        }
    }
}

/// `$MANGADL_HOME/config/device.json` (стенд E2E), иначе `app_config_dir`.
pub fn path(app_config_dir: Option<PathBuf>) -> Option<PathBuf> {
    mangadl_core::tokens::home_override()
        .map(|h| h.join("config"))
        .or(app_config_dir)
        .map(|d| d.join(FILE))
}

/// Битый или отсутствующий файл → умолчания. (install_id — у S1:
/// `<config>/install_id`, account_hub.)
pub fn load_or_init(path: &Path) -> DeviceConfig {
    std::fs::read_to_string(path)
        .ok()
        .and_then(|s| serde_json::from_str(&s).ok())
        .unwrap_or_default()
}

/// Атомарная запись: tmp + rename.
pub fn save(path: &Path, cfg: &DeviceConfig) -> std::io::Result<()> {
    if let Some(dir) = path.parent() {
        std::fs::create_dir_all(dir)?;
    }
    let tmp = path.with_extension("json.tmp");
    std::fs::write(&tmp, serde_json::to_vec_pretty(cfg)?)?;
    std::fs::rename(&tmp, path)
}

/// Состояние в `app.manage`: копия в памяти + путь для записи.
pub struct DeviceState {
    path: Option<PathBuf>,
    cfg: Mutex<DeviceConfig>,
}

impl DeviceState {
    pub fn new(path: Option<PathBuf>) -> Self {
        let cfg = path.as_deref().map(load_or_init).unwrap_or_default();
        Self {
            path,
            cfg: Mutex::new(cfg),
        }
    }

    pub fn get(&self) -> DeviceConfig {
        self.cfg.lock().unwrap_or_else(|e| e.into_inner()).clone()
    }

    pub fn update(&self, f: impl FnOnce(&mut DeviceConfig)) -> Result<DeviceConfig, String> {
        let mut cfg = self.cfg.lock().unwrap_or_else(|e| e.into_inner());
        f(&mut cfg);
        if let Some(p) = &self.path {
            save(p, &cfg).map_err(|e| format!("не удалось сохранить настройки устройства: {e}"))?;
        }
        Ok(cfg.clone())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn missing_or_broken_file_gives_defaults() {
        let tmp = tempfile::tempdir().unwrap();
        let p = tmp.path().join("cfg").join(FILE);
        assert!(load_or_init(&p).tray, "трей по умолчанию включён (D43)");
        std::fs::create_dir_all(p.parent().unwrap()).unwrap();
        std::fs::write(&p, b"{broken").unwrap();
        assert!(load_or_init(&p).tray);
    }

    #[test]
    fn state_update_persists() {
        let tmp = tempfile::tempdir().unwrap();
        let p = tmp.path().join(FILE);
        let st = DeviceState::new(Some(p.clone()));
        st.update(|c| c.tray = false).unwrap();
        assert!(!load_or_init(&p).tray);
        assert!(!st.get().tray);
    }

    #[test]
    fn no_path_still_works_in_memory() {
        let st = DeviceState::new(None);
        assert!(
            st.update(|c| c.tray_hint_shown = true)
                .unwrap()
                .tray_hint_shown
        );
    }
}
