//! Логины сайтов в аккаунте (D7) + мастер (D32). Кэш `<аккаунт>/tokens.json`
//! (формат v2) — для `registry::create_source` и агрегатора.
use std::collections::{BTreeMap, HashMap};
use std::path::PathBuf;

use mangadl_sync::ipc::TokenOrigin;
use mangadl_sync::Kind;
use serde_json::json;

use crate::{Account, AccountError};

impl Account {
    pub fn save_site_token(&self, source: &str, token: &str) -> Result<(), AccountError> {
        self.put_local(Kind::SiteToken, "", source, Some(json!({"token": token})))?;
        Ok(())
    }

    pub fn clear_site_token(&self, source: &str) -> Result<(), AccountError> {
        self.put_local(Kind::SiteToken, "", source, None)?;
        Ok(())
    }

    fn personal(&self) -> Result<HashMap<String, String>, AccountError> {
        Ok(self
            .list(Kind::SiteToken)?
            .into_iter()
            .filter_map(|r| Some((r.key, r.value?.get("token")?.as_str()?.to_string())))
            .filter(|(_, t)| !t.is_empty())
            .collect())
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
        let master: HashMap<String, String> = self
            .meta_get("master")?
            .and_then(|s| serde_json::from_str(&s).ok())
            .unwrap_or_default();
        Ok(if master.contains_key(source) {
            TokenOrigin::Master
        } else {
            TokenOrigin::None
        })
    }

    /// Эффективный токен: личный, иначе мастер.
    pub fn effective_tokens(&self) -> Result<HashMap<String, String>, AccountError> {
        let mut out: HashMap<String, String> = self
            .meta_get("master")?
            .and_then(|s| serde_json::from_str(&s).ok())
            .unwrap_or_default();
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
}
