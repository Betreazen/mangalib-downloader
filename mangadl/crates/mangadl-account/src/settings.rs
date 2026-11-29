//! Синхронизируемые настройки (спека §3): остальные остаются на устройстве.
use mangadl_sync::{Kind, SYNCED_SETTINGS};
use serde_json::{Map, Value};

use crate::{Account, AccountError};

impl Account {
    pub fn settings_get(&self) -> Result<Map<String, Value>, AccountError> {
        Ok(self
            .list(Kind::Setting)?
            .into_iter()
            .filter_map(|r| Some((r.key, r.value?)))
            .collect())
    }

    /// Только ключи из `SYNCED_SETTINGS`; прочие молча игнорируются.
    pub fn settings_patch(
        &self,
        patch: &Map<String, Value>,
    ) -> Result<Map<String, Value>, AccountError> {
        for (k, v) in patch
            .iter()
            .filter(|(k, _)| SYNCED_SETTINGS.contains(&k.as_str()))
        {
            self.put_local(Kind::Setting, "", k, Some(v.clone()))?;
        }
        self.settings_get()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_synced_settings_are_stored() {
        let tmp = tempfile::tempdir().unwrap();
        let a = Account::open(tmp.path(), "d").unwrap();
        let patch = serde_json::json!({"theme": "dark", "outputRoot": "C:/x"});
        let got = a.settings_patch(patch.as_object().unwrap()).unwrap();
        assert_eq!(Value::Object(got), serde_json::json!({"theme": "dark"}));
    }
}
