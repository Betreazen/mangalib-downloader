//! TitleState как проекция записей аккаунта: формы IPC v2 не меняются (спека §11).
use mangadl_core::library::{MangaMeta, TitleState};
use mangadl_sync::title::{records_to_state, state_to_records, title_value};
use mangadl_sync::Kind;

use crate::{Account, AccountError};

impl Account {
    pub fn title_state(&self, uid: &str) -> Result<TitleState, AccountError> {
        Ok(records_to_state(&self.scope_records(uid)?))
    }

    /// Каждое поле патча — локальная правка; время из патча фронта не используется.
    pub fn patch_state(&self, uid: &str, patch: &TitleState) -> Result<TitleState, AccountError> {
        for r in state_to_records(uid, patch, self.device_id()) {
            self.put_local(r.kind, uid, &r.key, r.value)?;
        }
        self.title_state(uid)
    }

    /// Удаление закладки — tombstone: она не вернётся с другого устройства.
    pub fn remove_bookmark(&self, uid: &str, key: &str) -> Result<TitleState, AccountError> {
        self.put_local(Kind::Bookmark, uid, key, None)?;
        self.title_state(uid)
    }

    /// Запись `title` из manga.json: по ней сервер склеивает дубли (спека §4).
    pub fn put_title(&self, meta: &MangaMeta) -> Result<bool, AccountError> {
        self.put_local(Kind::Title, &meta.uid, "", Some(title_value(meta)))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn patch_maps_to_records_and_bookmark_tombstone_sticks() {
        let tmp = tempfile::tempdir().unwrap();
        let a = Account::open(tmp.path(), "d").unwrap();
        let patch: TitleState = serde_json::from_str(
            r#"{"bookmarks":{"1-1:3":{"chapter":"1-1","page":3,"updated_at":1}}}"#,
        )
        .unwrap();
        assert_eq!(a.patch_state("u1", &patch).unwrap().bookmarks.len(), 1);
        assert!(a
            .remove_bookmark("u1", "1-1:3")
            .unwrap()
            .bookmarks
            .is_empty());
        let rec = a.get(Kind::Bookmark, "u1", "1-1:3").unwrap().unwrap();
        assert!(rec.value.is_none(), "tombstone");
    }
}
