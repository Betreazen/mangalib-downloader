//! Логины сайтов в аккаунте (D7) + мастер (D32). Кэш `<аккаунт>/tokens.json`
//! (формат v2) — для `registry::create_source` и агрегатора.
//!
//! Сайты с ротирующейся сессией (`session_jar::device_local`, ReadManga) — вход
//! только на этом устройстве: токен лежит в `meta` (не синкается), записи
//! `SiteToken` этих сайтов с сервера и мастер-токен игнорируются, а своя
//! прежняя синкнутая запись гасится tombstone (сервер её забывает).
use std::collections::{BTreeMap, HashMap};
use std::path::PathBuf;

use mangadl_core::session_jar::{device_local, device_local_sources};
use mangadl_sync::ipc::TokenOrigin;
use mangadl_sync::Kind;
use serde_json::json;

use crate::{Account, AccountError};

/// Ключ `meta` с локальным (не синкаемым) токеном сайта.
fn local_key(source: &str) -> String {
    format!("site_token_local:{source}")
}

impl Account {
    pub fn save_site_token(&self, source: &str, token: &str) -> Result<(), AccountError> {
        if device_local(source) {
            self.meta_set(&local_key(source), token)?;
            return self.forget_synced_token(source);
        }
        self.put_local(Kind::SiteToken, "", source, Some(json!({"token": token})))?;
        Ok(())
    }

    pub fn clear_site_token(&self, source: &str) -> Result<(), AccountError> {
        if device_local(source) {
            self.meta_del(&local_key(source))?;
            return self.forget_synced_token(source);
        }
        self.put_local(Kind::SiteToken, "", source, None)?;
        Ok(())
    }

    /// Живую синкнутую запись входа сайта гасим tombstone (в outbox — сервер и
    /// другие устройства её забудут). Нет записи или уже погашена — no-op.
    fn forget_synced_token(&self, source: &str) -> Result<(), AccountError> {
        let live = self
            .get(Kind::SiteToken, "", source)?
            .is_some_and(|r| r.value.is_some());
        if live {
            self.put_local(Kind::SiteToken, "", source, None)?;
        }
        Ok(())
    }

    /// Миграция (при открытии аккаунта): вход device-local сайта, сохранённый
    /// этим устройством ещё синкаемой записью, переезжает в локальный; запись
    /// гасится. Чужую запись (вход с другого устройства) не берём — это и есть
    /// общий jar, который сожгли бы ротации.
    pub(crate) fn adopt_device_local_tokens(&self) -> Result<(), AccountError> {
        for &source in device_local_sources() {
            let Some(r) = self.get(Kind::SiteToken, "", source)? else {
                continue;
            };
            let token = r
                .value
                .as_ref()
                .and_then(|v| v.get("token")?.as_str())
                .filter(|t| !t.is_empty())
                .map(str::to_string);
            let Some(token) = token else {
                continue;
            };
            if r.device == self.device_id() && self.meta_get(&local_key(source))?.is_none() {
                self.meta_set(&local_key(source), &token)?;
            }
            self.put_local(Kind::SiteToken, "", source, None)?;
        }
        Ok(())
    }

    fn personal(&self) -> Result<HashMap<String, String>, AccountError> {
        let mut out: HashMap<String, String> = self
            .list(Kind::SiteToken)?
            .into_iter()
            .filter(|r| !device_local(&r.key))
            .filter_map(|r| Some((r.key, r.value?.get("token")?.as_str()?.to_string())))
            .filter(|(_, t)| !t.is_empty())
            .collect();
        for &source in device_local_sources() {
            if let Some(t) = self.meta_get(&local_key(source))?.filter(|t| !t.is_empty()) {
                out.insert(source.to_string(), t);
            }
        }
        Ok(out)
    }

    /// Мастер-токены без device-local сайтов (общий jar на всех сожгли бы).
    fn master(&self) -> Result<HashMap<String, String>, AccountError> {
        let mut m: HashMap<String, String> = self
            .meta_get("master")?
            .and_then(|s| serde_json::from_str(&s).ok())
            .unwrap_or_default();
        m.retain(|k, _| !device_local(k));
        Ok(m)
    }

    /// Сайты с личным токеном (сами токены фронту не отдаём).
    pub fn site_token_ids(&self) -> Result<Vec<String>, AccountError> {
        let mut ids: Vec<String> = self.personal()?.into_keys().collect();
        ids.sort();
        Ok(ids)
    }

    /// Мастер-токены с сервера (`/v1/tokens/master`): кэш в meta.
    pub fn set_master(&self, m: &BTreeMap<String, String>) -> Result<(), AccountError> {
        let s = serde_json::to_string(m).unwrap_or_default();
        self.meta_set("master", &s)
    }

    /// Откуда токен сайта (D43): личный вход, мастер или нужен вход.
    pub fn token_origin(&self, source: &str) -> Result<TokenOrigin, AccountError> {
        if self.personal()?.contains_key(source) {
            return Ok(TokenOrigin::Personal);
        }
        Ok(if self.master()?.contains_key(source) {
            TokenOrigin::Master
        } else {
            TokenOrigin::None
        })
    }

    /// Эффективный токен: личный, иначе мастер.
    pub fn effective_tokens(&self) -> Result<HashMap<String, String>, AccountError> {
        let mut out = self.master()?;
        out.extend(self.personal()?);
        Ok(out)
    }

    /// Атомарно пишет `<аккаунт>/tokens.json` с эффективными токенами.
    pub fn write_tokens_cache(&self) -> Result<PathBuf, AccountError> {
        let path = self.dir().join("tokens.json");
        let tmp = path.with_extension("json.tmp");
        let body = serde_json::to_vec_pretty(&self.effective_tokens()?).unwrap_or_default();
        std::fs::write(&tmp, body)?;
        std::fs::rename(&tmp, &path)?;
        Ok(path)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn personal_beats_master_and_cache_is_written() {
        let tmp = tempfile::tempdir().unwrap();
        let a = Account::open(tmp.path(), "d").unwrap();
        let master = BTreeMap::from([
            ("mangalib".to_string(), "M".to_string()),
            ("remanga".to_string(), "R".to_string()),
        ]);
        a.set_master(&master).unwrap();
        a.save_site_token("mangalib", "P").unwrap();
        let eff = a.effective_tokens().unwrap();
        assert_eq!(
            (eff["mangalib"].as_str(), eff["remanga"].as_str()),
            ("P", "R")
        );
        let path = a.write_tokens_cache().unwrap();
        assert_eq!(mangadl_core::tokens::load_tokens_from(&path), eff);
        a.clear_site_token("mangalib").unwrap();
        assert_eq!(a.effective_tokens().unwrap()["mangalib"], "M");
        assert!(a.site_token_ids().unwrap().is_empty());
        assert_eq!(a.token_origin("mangalib").unwrap(), TokenOrigin::Master);
        a.save_site_token("remanga", "мой").unwrap();
        assert_eq!(a.token_origin("remanga").unwrap(), TokenOrigin::Personal);
        assert_eq!(a.token_origin("comx").unwrap(), TokenOrigin::None);
    }

    #[test]
    fn readmanga_is_device_local_master_and_foreign_records_ignored() {
        let tmp = tempfile::tempdir().unwrap();
        let a = Account::open(tmp.path(), "pc").unwrap();
        a.set_master(&BTreeMap::from([(
            "readmanga".to_string(),
            "Cookie: общий".to_string(),
        )]))
        .unwrap();
        assert_eq!(a.token_origin("readmanga").unwrap(), TokenOrigin::None);
        assert!(!a.effective_tokens().unwrap().contains_key("readmanga"));
        // Запись с другого устройства (старый клиент) — не наш вход.
        let foreign = mangadl_sync::Record {
            kind: Kind::SiteToken,
            scope: String::new(),
            key: "readmanga".into(),
            value: Some(json!({"token": "Cookie: чужой"})),
            updated_at: 1,
            device: "phone".into(),
        };
        a.merge_in(&foreign, false).unwrap();
        assert!(!a.effective_tokens().unwrap().contains_key("readmanga"));
        drop(a);
        let a = Account::open(tmp.path(), "pc").unwrap();
        assert!(!a.effective_tokens().unwrap().contains_key("readmanga"));
        assert_eq!(
            a.get(Kind::SiteToken, "", "readmanga")
                .unwrap()
                .unwrap()
                .value,
            None
        );
        a.save_site_token("readmanga", "Cookie: свой").unwrap();
        assert_eq!(a.token_origin("readmanga").unwrap(), TokenOrigin::Personal);
        assert_eq!(a.site_token_ids().unwrap(), vec!["readmanga".to_string()]);
        a.clear_site_token("readmanga").unwrap();
        assert!(a.site_token_ids().unwrap().is_empty());
    }
}
