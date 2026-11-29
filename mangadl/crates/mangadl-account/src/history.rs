//! История поиска и «недавно смотрел» (D18): 50 последних, лишние — tombstones.
pub use mangadl_sync::ipc::{HistoryItem, HistoryKind};
use mangadl_sync::{Kind, HISTORY_LIMIT};
use serde_json::Value;

use crate::{Account, AccountError};

fn kind_of(k: HistoryKind) -> Kind {
    match k {
        HistoryKind::Search => Kind::Search,
        HistoryKind::Recent => Kind::Recent,
    }
}

impl Account {
    pub fn history_push(
        &self,
        kind: HistoryKind,
        key: &str,
        value: Value,
    ) -> Result<(), AccountError> {
        let k = kind_of(kind);
        // Повтор того же запроса должен подняться наверх, а put_local с тем же
        // значением — no-op; поэтому время освежаем через tombstone → значение.
        let same = self
            .get(k, "", key)?
            .is_some_and(|r| r.value.as_ref() == Some(&value));
        if same {
            self.put_local(k, "", key, None)?;
        }
        self.put_local(k, "", key, Some(value))?;
        for old in self.history_list(kind)?.into_iter().skip(HISTORY_LIMIT) {
            self.put_local(k, "", &old.key, None)?;
        }
        Ok(())
    }

    /// «×» у недавнего запроса или «недавно смотрел» (D18): tombstone.
    pub fn history_remove(&self, kind: HistoryKind, key: &str) -> Result<(), AccountError> {
        self.put_local(kind_of(kind), "", key, None)?;
        Ok(())
    }

    /// «Очистить»: tombstones на все живые записи вида.
    pub fn history_clear(&self, kind: HistoryKind) -> Result<usize, AccountError> {
        let items = self.history_list(kind)?;
        for it in &items {
            self.put_local(kind_of(kind), "", &it.key, None)?;
        }
        Ok(items.len())
    }

    /// Живые записи истории, новые сначала.
    pub fn history_list(&self, kind: HistoryKind) -> Result<Vec<HistoryItem>, AccountError> {
        let mut items: Vec<HistoryItem> = self
            .list(kind_of(kind))?
            .into_iter()
            .filter_map(|r| {
                Some(HistoryItem {
                    value: r.value?,
                    key: r.key,
                    updated_at: r.updated_at,
                })
            })
            .collect();
        items.sort_by_key(|i| std::cmp::Reverse(i.updated_at));
        Ok(items)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn keeps_last_50_newest_first_and_repeat_goes_up() {
        let tmp = tempfile::tempdir().unwrap();
        let a = Account::open(tmp.path(), "d").unwrap();
        for i in 0..55 {
            let key = format!("q{i}");
            a.history_push(HistoryKind::Search, &key, serde_json::json!({"q": i}))
                .unwrap();
        }
        let list = a.history_list(HistoryKind::Search).unwrap();
        assert_eq!(list.len(), 50);
        assert_eq!(list[0].key, "q54");
        let tombs = a.list(Kind::Search).unwrap();
        assert_eq!(tombs.iter().filter(|r| r.value.is_none()).count(), 5);
        a.history_push(HistoryKind::Search, "q10", serde_json::json!({"q": 10}))
            .unwrap();
        assert_eq!(a.history_list(HistoryKind::Search).unwrap()[0].key, "q10");
        a.history_remove(HistoryKind::Search, "q10").unwrap();
        assert_eq!(a.history_list(HistoryKind::Search).unwrap().len(), 49);
        assert_eq!(a.history_clear(HistoryKind::Search).unwrap(), 49);
        assert!(a.history_list(HistoryKind::Search).unwrap().is_empty());
    }
}
