//! Подсказки серверного трекера (спека S3 §6.2): после синка — записи
//! `kind = tracker`, изменившиеся с прошлого раза, по отслеживаемым тайтлам.
//! Что с ними делать (качать или уведомить), решает `autodl::decide` S4;
//! новые главы без похода на сайт — `tracker::pending_from_hint` ядра.
use std::collections::{BTreeMap, HashSet};

use mangadl_sync::{Kind, VERSION_HEADER};
use serde_json::Value;

use crate::client::SyncClient;
use crate::{Account, AccountError};

/// Состояние сайта у серверного трекера (`GET /v1/tracker/status`).
#[derive(Clone, Debug, serde::Deserialize)]
pub struct SiteStatus {
    /// `ok` | `down` | `client`.
    pub state: String,
    #[serde(default)]
    pub until: Option<i64>,
    #[serde(default)]
    pub last_ok_at: Option<i64>,
}

#[derive(Clone, Debug, serde::Deserialize)]
pub struct TrackerStatus {
    pub interval_ms: i64,
    pub sites: BTreeMap<String, SiteStatus>,
}

impl TrackerStatus {
    /// Сайты, которые сервер сам проверяет (`ok`): клиентский таймер их
    /// пропускает (`TrackOpts.only = |sid| !covered.contains(sid)`). Ещё не
    /// опрошенные, `down` и `client` клиент проверяет сам (D15).
    pub fn covered(&self) -> HashSet<String> {
        self.sites
            .iter()
            .filter(|(_, s)| s.state == "ok")
            .map(|(id, _)| id.clone())
            .collect()
    }
}

/// Статус серверного трекера. Нет связи/входа — ошибка: тогда клиент
/// проверяет все сайты сам, как в v2.
pub async fn fetch_status(c: &SyncClient) -> Result<TrackerStatus, AccountError> {
    let http = mangadl_core::http::client_builder()
        .timeout(std::time::Duration::from_secs(15))
        .build()
        .map_err(|e| AccountError::Http(e.to_string()))?;
    let resp = http
        .get(format!("{}/v1/tracker/status", c.base))
        .bearer_auth(&c.session)
        .header(VERSION_HEADER, &c.version)
        .send()
        .await
        .map_err(|e| AccountError::Http(e.to_string()))?;
    let status = resp.status().as_u16();
    if !resp.status().is_success() {
        return Err(AccountError::Server {
            status,
            code: "tracker_status".into(),
            message: format!("статус трекера: сервер ответил {status}"),
        });
    }
    resp.json()
        .await
        .map_err(|e| AccountError::Http(e.to_string()))
}

/// Новое на сайте по тайтлу аккаунта.
#[derive(Clone, Debug, PartialEq, Eq, serde::Serialize)]
pub struct Hint {
    pub uid: String,
    pub source_id: String,
    pub manga_id: String,
    /// Ключи глав «том-номер», появившиеся при последнем изменении.
    pub new: Vec<String>,
}

fn seen_key(uid: &str, source_id: &str) -> String {
    format!("tracker_seen:{uid}:{source_id}")
}

fn is_tracked(acc: &Account, uid: &str) -> Result<bool, AccountError> {
    Ok(acc
        .get(Kind::Tracked, uid, "")?
        .and_then(|r| r.value)
        .and_then(|v| v.as_bool())
        .unwrap_or(false))
}

/// Забрать подсказки и сдвинуть отметки «видели». Первая встреча записи
/// подсказки не даёт — только ставит отметку: иначе новое устройство приняло
/// бы прошлые главы за свежие. Запись с пустым `new` (базовая) — тоже нет.
pub fn take_hints(acc: &Account) -> Result<Vec<Hint>, AccountError> {
    let mut out = Vec::new();
    for r in acc.list(Kind::Tracker)? {
        let Some(v) = r.value.as_ref() else { continue };
        let changed_at = v["changed_at"].as_i64().unwrap_or(0);
        let key = seen_key(&r.scope, &r.key);
        let seen = acc.meta_get(&key)?.and_then(|s| s.parse::<i64>().ok());
        if seen.is_some_and(|s| changed_at <= s) {
            continue;
        }
        acc.meta_set(&key, &changed_at.to_string())?;
        let new: Vec<String> = v["new"]
            .as_array()
            .map(|a| {
                a.iter()
                    .filter_map(Value::as_str)
                    .map(String::from)
                    .collect()
            })
            .unwrap_or_default();
        if seen.is_none() || new.is_empty() || !is_tracked(acc, &r.scope)? {
            continue;
        }
        out.push(Hint {
            uid: r.scope.clone(),
            source_id: r.key.clone(),
            manga_id: v["manga_id"].as_str().unwrap_or_default().into(),
            new,
        });
    }
    Ok(out)
}

#[cfg(test)]
mod tests {
    use super::*;
    use mangadl_sync::Record;
    use serde_json::json;

    fn acc() -> (tempfile::TempDir, Account) {
        let tmp = tempfile::tempdir().unwrap();
        let a = Account::open(tmp.path(), "pc").unwrap();
        (tmp, a)
    }

    /// Запись трекера так, как её принёс бы пулл от сервера.
    fn server_rec(a: &Account, uid: &str, sid: &str, new: &[&str], changed_at: i64) {
        let r = Record {
            kind: Kind::Tracker,
            scope: uid.into(),
            key: sid.into(),
            value: Some(
                json!({ "manga_id": "m1", "count": 3, "last": "1-3", "new": new, "changed_at": changed_at }),
            ),
            updated_at: changed_at,
            device: "server".into(),
        };
        a.merge_in(&r, false).unwrap();
    }

    #[test]
    fn first_sight_only_marks_then_changes_give_hints() {
        let (_t, a) = acc();
        a.put_local(Kind::Tracked, "u1", "", Some(json!(true)))
            .unwrap();
        server_rec(&a, "u1", "s1", &["1-2"], 100);
        assert!(
            take_hints(&a).unwrap().is_empty(),
            "первая встреча — без подсказки"
        );

        server_rec(&a, "u1", "s1", &["1-3"], 200);
        let h = take_hints(&a).unwrap();
        assert_eq!(
            h,
            vec![Hint {
                uid: "u1".into(),
                source_id: "s1".into(),
                manga_id: "m1".into(),
                new: vec!["1-3".into()]
            }]
        );
        assert!(
            take_hints(&a).unwrap().is_empty(),
            "отметка сдвинута — повтора нет"
        );
    }

    #[test]
    fn untracked_baseline_and_tombstone_give_nothing() {
        let (_t, a) = acc();
        server_rec(&a, "u1", "s1", &[], 100);
        take_hints(&a).unwrap();
        server_rec(&a, "u1", "s1", &["1-3"], 200);
        assert!(take_hints(&a).unwrap().is_empty(), "тайтл не отслеживается");

        a.put_local(Kind::Tracked, "u2", "", Some(json!(true)))
            .unwrap();
        server_rec(&a, "u2", "s1", &[], 100);
        take_hints(&a).unwrap();
        server_rec(&a, "u2", "s1", &[], 300);
        assert!(take_hints(&a).unwrap().is_empty(), "базовая запись без new");

        a.merge_in(
            &Record {
                kind: Kind::Tracker,
                scope: "u2".into(),
                key: "s1".into(),
                value: None,
                updated_at: 400,
                device: "server".into(),
            },
            false,
        )
        .unwrap();
        assert!(take_hints(&a).unwrap().is_empty(), "tombstone");
    }
}
