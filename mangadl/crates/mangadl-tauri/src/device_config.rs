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
    /// Стабильный id установки: повторный вход не плодит устройства (D46/Q-S4-2).
    pub install_id: String,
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
            install_id: String::new(),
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

/// Битый или отсутствующий файл → умолчания; пустой `install_id` выдаётся и
/// сразу сохраняется.
pub fn load_or_init(path: &Path) -> DeviceConfig {
    let mut cfg: DeviceConfig = std::fs::read_to_string(path)
        .ok()
        .and_then(|s| serde_json::from_str(&s).ok())
        .unwrap_or_default();
    if cfg.install_id.is_empty() {
        cfg.install_id = uuid::Uuid::new_v4().to_string();
        if let Err(e) = save(path, &cfg) {
            tracing::warn!(error = %e, path = %path.display(), "device.json не записан");
        }
    }
    cfg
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
    fn missing_or_broken_file_gives_defaults_and_install_id() {
        let tmp = tempfile::tempdir().unwrap();
        let p = tmp.path().join("cfg").join(FILE);
        let a = load_or_init(&p);
        assert!(a.tray, "трей по умолчанию включён (D43)");
        assert_eq!(a.install_id.len(), 36);
        assert_eq!(
            load_or_init(&p).install_id,
            a.install_id,
            "id сохранён и стабилен"
        );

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
