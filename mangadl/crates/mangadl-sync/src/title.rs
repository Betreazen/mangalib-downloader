//! Проекция v2-`TitleState` ↔ записи v3. IPC-формы `state_get`/`state_patch`
//! не меняются: фронт видит прежний TitleState (спека §3). Секунды v2 ↔ мс v3.

use mangadl_core::library::{
    Bookmark, MangaMeta, Progress, ReadMark, ReaderPrefs, TitleState, Tracked,
};
use serde_json::{json, Value};

use crate::{Kind, Record};

fn rec(kind: Kind, uid: &str, key: &str, value: Value, secs: u64, device: &str) -> Record {
    Record {
        kind,
        scope: uid.into(),
        key: key.into(),
        value: Some(value),
        updated_at: secs as i64 * 1000,
        device: device.into(),
    }
}

pub fn state_to_records(uid: &str, st: &TitleState, device: &str) -> Vec<Record> {
    let mut out = Vec::new();
    if let Some(t) = &st.tracked {
        out.push(rec(
            Kind::Tracked,
            uid,
            "",
            json!(t.value),
            t.updated_at,
            device,
        ));
    }
    if let Some(p) = &st.progress {
        let v = json!({"chapter": p.chapter, "page": p.page});
        out.push(rec(Kind::Progress, uid, "", v, p.updated_at, device));
    }
    for (k, r) in &st.read {
        out.push(rec(Kind::Read, uid, k, json!({}), r.updated_at, device));
    }
    for (k, b) in &st.bookmarks {
        let v = json!({"chapter": b.chapter, "page": b.page, "note": b.note});
        out.push(rec(Kind::Bookmark, uid, k, v, b.updated_at, device));
    }
    if let Some(r) = &st.reader {
        let v = json!({"rtl": r.rtl, "mirror": r.mirror, "mode": r.mode, "zoom": r.zoom});
        out.push(rec(Kind::Reader, uid, "", v, r.updated_at, device));
    }
    out
}

fn secs(r: &Record) -> u64 {
    (r.updated_at.max(0) / 1000) as u64
}

fn text(v: &Value, k: &str) -> String {
    v.get(k)
        .and_then(Value::as_str)
        .unwrap_or_default()
        .to_string()
}

fn page(v: &Value) -> u32 {
    v.get("page").and_then(Value::as_u64).unwrap_or(0) as u32
}

fn flag(v: &Value, k: &str) -> bool {
    v.get(k).and_then(Value::as_bool).unwrap_or(false)
}

pub fn records_to_state(records: &[Record]) -> TitleState {
    let mut st = TitleState::default();
    for r in records {
        let Some(v) = &r.value else { continue };
        let t = secs(r);
        match r.kind {
            Kind::Tracked => {
                st.tracked = Some(Tracked {
                    value: v.as_bool().unwrap_or(false),
                    updated_at: t,
                })
            }
            Kind::Progress => {
                st.progress = Some(Progress {
                    chapter: text(v, "chapter"),
                    page: page(v),
                    updated_at: t,
                })
            }
            Kind::Read => {
                st.read.insert(r.key.clone(), ReadMark { updated_at: t });
            }
            Kind::Bookmark => {
                let bm = Bookmark {
                    chapter: text(v, "chapter"),
                    page: page(v),
                    note: text(v, "note"),
                    updated_at: t,
                };
                st.bookmarks.insert(r.key.clone(), bm);
            }
            Kind::Reader => {
                st.reader = Some(ReaderPrefs {
                    rtl: flag(v, "rtl"),
                    mirror: flag(v, "mirror"),
                    mode: text(v, "mode"),
                    zoom: text(v, "zoom"),
                    updated_at: t,
                })
            }
            _ => {}
        }
    }
    st
}

/// Значение записи `title` из manga.json (склейка дублей на сервере, спека §4).
/// `adult` — метка 18+ из manga.json (D14); неизвестно = false.
pub fn title_value(meta: &MangaMeta) -> Value {
    json!({
        "title": meta.title,
        "norm_title": meta.norm_title,
        "sources": meta.sources,
        "cover_url": meta.cover_url,
        "adult": meta.adult.unwrap_or(false),
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    fn sample() -> TitleState {
        let mut st = TitleState {
            tracked: Some(Tracked {
                value: true,
                updated_at: 100,
            }),
            progress: Some(Progress {
                chapter: "1-5".into(),
                page: 12,
                updated_at: 101,
            }),
            reader: Some(ReaderPrefs {
                rtl: true,
                mirror: false,
                mode: "scroll".into(),
                zoom: "width".into(), // круг проекции держит и масштаб (S2, D27)
                updated_at: 104,
            }),
            ..TitleState::default()
        };
        st.read.insert("1-4".into(), ReadMark { updated_at: 102 });
        st.bookmarks.insert(
            "1-5:3".into(),
            Bookmark {
                chapter: "1-5".into(),
                page: 3,
                note: "тут".into(),
                updated_at: 103,
            },
        );
        st
    }

    #[test]
    fn roundtrip_seconds_through_millis() {
        let recs = state_to_records("u1", &sample(), "dev");
        assert_eq!(recs.len(), 5);
        assert!(recs
            .iter()
            .all(|r| r.scope == "u1" && r.updated_at % 1000 == 0));
        let p = recs.iter().find(|r| r.kind == Kind::Progress).unwrap();
        assert_eq!(p.updated_at, 101_000);
        assert_eq!(records_to_state(&recs), sample());
    }

    #[test]
    fn tombstones_are_skipped() {
        let mut recs = state_to_records("u1", &sample(), "dev");
        recs.iter_mut()
            .find(|r| r.kind == Kind::Bookmark)
            .unwrap()
            .value = None;
        assert!(records_to_state(&recs).bookmarks.is_empty());
    }

    #[test]
    fn title_value_has_sources() {
        let mut m = MangaMeta::new("Берсерк");
        m.sources.insert("mangalib".into(), "12".into());
        let v = title_value(&m);
        assert_eq!(v["sources"]["mangalib"], "12");
        assert_eq!(v["norm_title"], m.norm_title.as_str());
    }
}
