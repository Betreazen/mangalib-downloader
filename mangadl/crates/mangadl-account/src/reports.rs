//! Счётчик ошибок источников и паник (D38). Живёт в памяти, уходит раз в синк.
//! ponytail: при выходе неотправленное теряется — это статистика, не данные.
use std::collections::BTreeMap;
use std::sync::Mutex;

use mangadl_sync::ReportItem;

type Key = (Option<String>, String, String);

#[derive(Default)]
pub struct ReportBuffer(Mutex<BTreeMap<Key, u32>>);

impl ReportBuffer {
    pub fn add(&self, source: Option<&str>, step: &str, kind: &str) {
        let mut m = self.0.lock().unwrap_or_else(|p| p.into_inner());
        *m.entry((source.map(String::from), step.into(), kind.into()))
            .or_default() += 1;
    }

    pub fn drain(&self, app_version: &str) -> Vec<ReportItem> {
        let taken = std::mem::take(&mut *self.0.lock().unwrap_or_else(|p| p.into_inner()));
        taken
            .into_iter()
            .map(|((source_id, step, kind), count)| ReportItem {
                source_id,
                step,
                kind,
                count,
                app_version: app_version.into(),
            })
            .collect()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn aggregates_and_drains() {
        let b = ReportBuffer::default();
        b.add(Some("comx"), "pages", "http_5xx");
        b.add(Some("comx"), "pages", "http_5xx");
        b.add(None, "panic", "panic");
        let items = b.drain("0.3.0");
        assert_eq!(items.len(), 2);
        assert!(items.iter().any(|i| i.count == 2));
        assert!(b.drain("0.3.0").is_empty());
    }
}
