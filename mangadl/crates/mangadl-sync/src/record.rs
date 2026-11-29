//! Запись синхронизации и LWW-слияние (спека S1 §3, §16).

use serde::{Deserialize, Serialize};
use serde_json::{Map, Value};

/// Сервер не верит часам устройства дальше этого запаса.
pub const MAX_CLOCK_SKEW_MS: i64 = 5 * 60 * 1000;

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, PartialOrd, Ord, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Kind {
    Tracked,
    Progress,
    Read,
    Bookmark,
    Reader,
    Title,
    Search,
    Recent,
    Setting,
    SiteToken,
    // S4 (D46): один писатель на запись, сервер их не различает (кроме хука отзыва).
    Inventory,
    AutodlRule,
    Autodl,
    Command,
    CommandState,
    // S3 (D53): состояние серверного трекера по сайту; key = source_id.
    // Пишет только сервер (device = "server"), клиентский push отбрасывается.
    Tracker,
}

pub const ALL: [Kind; 16] = [
    Kind::Tracked,
    Kind::Progress,
    Kind::Read,
    Kind::Bookmark,
    Kind::Reader,
    Kind::Title,
    Kind::Search,
    Kind::Recent,
    Kind::Setting,
    Kind::SiteToken,
    Kind::Inventory,
    Kind::AutodlRule,
    Kind::Autodl,
    Kind::Command,
    Kind::CommandState,
    Kind::Tracker,
];

impl Kind {
    pub fn as_str(self) -> &'static str {
        match self {
            Kind::Tracked => "tracked",
            Kind::Progress => "progress",
            Kind::Read => "read",
            Kind::Bookmark => "bookmark",
            Kind::Reader => "reader",
            Kind::Title => "title",
            Kind::Search => "search",
            Kind::Recent => "recent",
            Kind::Setting => "setting",
            Kind::SiteToken => "site_token",
            Kind::Inventory => "inventory",
            Kind::AutodlRule => "autodl_rule",
            Kind::Autodl => "autodl",
            Kind::Command => "command",
            Kind::CommandState => "command_state",
            Kind::Tracker => "tracker",
        }
    }

    pub fn parse(s: &str) -> Option<Kind> {
        ALL.into_iter().find(|k| k.as_str() == s)
    }

    /// `scope` = uid тайтла: такие записи переезжают по алиасу.
    pub fn is_title_scoped(self) -> bool {
        matches!(
            self,
            Kind::Tracked
                | Kind::Progress
                | Kind::Read
                | Kind::Bookmark
                | Kind::Reader
                | Kind::Title
                | Kind::Inventory
                | Kind::Autodl
                | Kind::Tracker
        )
    }

    /// Виды, которые пишет только сервер: клиентский push таких записей отбрасывается.
    pub fn is_server_only(self) -> bool {
        self == Kind::Tracker
    }
}

/// Одно независимо меняющееся поле состояния. `value: None` — tombstone.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Record {
    pub kind: Kind,
    pub scope: String,
    pub key: String,
    pub value: Option<Value>,
    pub updated_at: i64,
    pub device: String,
}

fn newer(a: &Record, b: &Record) -> bool {
    (a.updated_at, a.device.as_str()) > (b.updated_at, b.device.as_str())
}

/// Объединение `sources` двух записей `title`: при конфликте — больший manga_id.
fn union_sources(a: Option<&Value>, b: Option<&Value>) -> Map<String, Value> {
    let mut out = Map::new();
    for v in [a, b].into_iter().flatten() {
        let Some(src) = v.get("sources").and_then(Value::as_object) else {
            continue;
        };
        for (sid, mid) in src {
            let keep = out.get(sid).is_some_and(|cur| cur.as_str() >= mid.as_str());
            if !keep {
                out.insert(sid.clone(), mid.clone());
            }
        }
    }
    out
}

/// Что хранить после прихода `incoming` поверх `current`; `None` — ничего не
/// изменилось. Общая для клиента и сервера, порядок прихода не влияет на итог:
/// поля — от победителя LWW, `sources` у `title` — объединение (полурешётки).
pub fn merge(current: Option<&Record>, incoming: &Record) -> Option<Record> {
    let Some(cur) = current else {
        return Some(incoming.clone());
    };
    let (winner, other) = if newer(incoming, cur) {
        (incoming, cur)
    } else {
        (cur, incoming)
    };
    let mut out = winner.clone();
    if winner.kind == Kind::Title {
        if let Some(Value::Object(obj)) = out.value.as_mut() {
            let src = union_sources(winner.value.as_ref(), other.value.as_ref());
            obj.insert("sources".into(), Value::Object(src));
        }
    }
    (out != *cur).then_some(out)
}

/// Прижимает время из будущего к часам сервера (спека §3 «Часы устройств»).
pub fn clamp_future(mut r: Record, server_now_ms: i64) -> Record {
    if r.updated_at > server_now_ms + MAX_CLOCK_SKEW_MS {
        r.updated_at = server_now_ms;
    }
    r
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    fn rec(kind: Kind, v: Option<Value>, t: i64, dev: &str) -> Record {
        Record {
            kind,
            scope: "u1".into(),
            key: "".into(),
            value: v,
            updated_at: t,
            device: dev.into(),
        }
    }

    #[test]
    fn newer_wins_older_loses() {
        let cur = rec(Kind::Tracked, Some(json!(true)), 10, "a");
        let new = rec(Kind::Tracked, Some(json!(false)), 11, "a");
        assert_eq!(merge(Some(&cur), &new), Some(new.clone()));
        assert_eq!(merge(Some(&new), &cur), None);
    }

    #[test]
    fn tie_broken_by_device() {
        let a = rec(Kind::Tracked, Some(json!(true)), 10, "a");
        let b = rec(Kind::Tracked, Some(json!(false)), 10, "b");
        assert_eq!(merge(Some(&a), &b), Some(b.clone()));
        assert_eq!(merge(Some(&b), &a), None);
    }

    #[test]
    fn identical_is_noop_and_empty_takes_incoming() {
        let a = rec(Kind::Tracked, Some(json!(true)), 10, "a");
        assert_eq!(merge(Some(&a), &a), None);
        assert_eq!(merge(None, &a), Some(a.clone()));
    }

    #[test]
    fn tombstone_vs_value_both_ways() {
        let val = rec(
            Kind::Bookmark,
            Some(json!({"chapter":"1-1","page":3,"note":""})),
            10,
            "a",
        );
        let del = rec(Kind::Bookmark, None, 11, "b");
        assert_eq!(merge(Some(&val), &del), Some(del.clone()));
        assert_eq!(merge(Some(&del), &val), None);
        let revived = rec(
            Kind::Bookmark,
            Some(json!({"chapter":"1-1","page":3,"note":"x"})),
            12,
            "a",
        );
        assert_eq!(merge(Some(&del), &revived), Some(revived.clone()));
    }

    #[test]
    fn title_unions_sources_bigger_manga_id_on_conflict() {
        let a = rec(
            Kind::Title,
            Some(json!({"title":"A","norm_title":"a","sources":{"mangalib":"1","x":"5"}})),
            10,
            "a",
        );
        let b = rec(
            Kind::Title,
            Some(json!({"title":"B","norm_title":"b","sources":{"remanga":"7","x":"9"}})),
            11,
            "b",
        );
        let ab = merge(Some(&a), &b).unwrap();
        let ba = merge(Some(&b), &a).unwrap();
        let want = json!({"mangalib":"1","remanga":"7","x":"9"});
        assert_eq!(ab.value.as_ref().unwrap()["sources"], want);
        assert_eq!(ab.value.as_ref().unwrap()["title"], "B");
        assert_eq!((ab.updated_at, ab.device.as_str()), (11, "b"));
        assert_eq!(ab, ba, "порядок слияния не важен");
        assert_eq!(merge(Some(&ab), &a), None, "повтор ничего не меняет");
    }

    #[test]
    fn future_time_is_clamped() {
        let now = 1_000_000;
        let r = rec(
            Kind::Tracked,
            Some(json!(true)),
            now + MAX_CLOCK_SKEW_MS + 1,
            "a",
        );
        assert_eq!(clamp_future(r, now).updated_at, now);
        let ok = rec(
            Kind::Tracked,
            Some(json!(true)),
            now + MAX_CLOCK_SKEW_MS,
            "a",
        );
        assert_eq!(clamp_future(ok, now).updated_at, now + MAX_CLOCK_SKEW_MS);
    }

    #[test]
    fn kind_roundtrips_as_snake_case() {
        assert_eq!(
            serde_json::to_value(Kind::SiteToken).unwrap(),
            json!("site_token")
        );
        assert_eq!(Kind::parse("site_token"), Some(Kind::SiteToken));
        assert!(Kind::Read.is_title_scoped() && !Kind::Search.is_title_scoped());
        for k in ALL {
            assert_eq!(serde_json::to_value(k).unwrap(), json!(k.as_str()), "{k:?}");
        }
        assert_eq!(Kind::parse("command_state"), Some(Kind::CommandState));
        assert_eq!(Kind::parse("autodl_rule"), Some(Kind::AutodlRule));
        assert!(Kind::Inventory.is_title_scoped() && Kind::Autodl.is_title_scoped());
        assert!(!Kind::Command.is_title_scoped() && !Kind::AutodlRule.is_title_scoped());
        assert!(Kind::Tracker.is_title_scoped() && Kind::Tracker.is_server_only());
        assert!(!Kind::Read.is_server_only());
    }
}
