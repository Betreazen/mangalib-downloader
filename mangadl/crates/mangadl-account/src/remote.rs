//! Тайтлы аккаунта без папки на этом устройстве (D60): скачаны на другом ПК,
//! но прогресс, закладки и отслеживание видны и правятся здесь — по uid.
use std::collections::{BTreeMap, HashSet};

use mangadl_core::library::Library;
use mangadl_sync::ipc::{RemoteTitle, TitleMeta, UidState};
use mangadl_sync::title::records_to_state;
use mangadl_sync::Kind;
use serde_json::Value;

use crate::{Account, AccountError};

fn meta_of(v: &Value) -> TitleMeta {
    let s = |k: &str| {
        v.get(k)
            .and_then(Value::as_str)
            .unwrap_or_default()
            .to_string()
    };
    TitleMeta {
        title: s("title"),
        cover_url: s("cover_url"),
        sources: v
            .get("sources")
            .and_then(Value::as_object)
            .map(|o| {
                o.iter()
                    .filter_map(|(k, v)| Some((k.clone(), v.as_str()?.to_string())))
                    .collect()
            })
            .unwrap_or_default(),
        adult: v.get("adult").and_then(Value::as_bool).unwrap_or(false),
    }
}

impl Account {
    /// Метаданные тайтла из записи `title` (uid по алиасу).
    pub fn title_meta(&self, uid: &str) -> Result<Option<TitleMeta>, AccountError> {
        Ok(self
            .get(Kind::Title, uid, "")?
            .and_then(|r| r.value)
            .map(|v| meta_of(&v)))
    }

    /// Состояние по uid — та же проекция, что `state_get`, + метаданные.
    pub fn state_by_uid(&self, uid: &str) -> Result<UidState, AccountError> {
        let uid = self.resolve_uid(uid)?;
        Ok(UidState {
            state: self.title_state(&uid)?,
            meta: self.title_meta(&uid)?,
            uid,
        })
    }

    /// Тайтлы аккаунта, которых нет среди `local_uids` (uid из manga.json
    /// этого устройства). Новые правки сначала.
    pub fn titles_without(
        &self,
        local_uids: &HashSet<String>,
    ) -> Result<Vec<RemoteTitle>, AccountError> {
        let local: HashSet<String> = local_uids
            .iter()
            .map(|u| self.resolve_uid(u))
            .collect::<Result<_, _>>()?;
        let mut out = Vec::new();
        for t in self.list(Kind::Title)? {
            let Some(v) = &t.value else { continue };
            if local.contains(&t.scope) {
                continue;
            }
            let recs = self.scope_records(&t.scope)?;
            let st = records_to_state(&recs);
            let m = meta_of(v);
            out.push(RemoteTitle {
                uid: t.scope.clone(),
                title: m.title,
                cover_url: m.cover_url,
                adult: m.adult,
                tracked: st.tracked.as_ref().is_some_and(|t| t.value),
                progress: st.progress,
                updated_at: recs
                    .iter()
                    .map(|r| r.updated_at)
                    .max()
                    .unwrap_or(t.updated_at),
            });
        }
        out.sort_by_key(|r| std::cmp::Reverse(r.updated_at));
        Ok(out)
    }

    /// «Убрать из Моё»: tombstones на запись `title` и состояние тайтла
    /// (отслеживание, прогресс, прочитанное, закладки, читалка), свои
    /// инвентарь и галочку автоскачки, а также «Недавно смотрел» по его
    /// источникам. Всё через outbox — синк разнесёт по устройствам (LWW).
    /// Записи других устройств (их инвентарь) и серверного трекера не трогаем.
    /// Ответ — сколько записей стёрто.
    pub fn forget_title(&self, uid: &str) -> Result<usize, AccountError> {
        let uid = self.resolve_uid(uid)?;
        let sources = self
            .title_meta(&uid)?
            .map(|m| m.sources)
            .unwrap_or_default();
        let me = self.device_id().to_string();
        let mut n = 0;
        for r in self.scope_records(&uid)? {
            let ours = match r.kind {
                Kind::Tracked
                | Kind::Progress
                | Kind::Read
                | Kind::Bookmark
                | Kind::Reader
                | Kind::Title => true,
                Kind::Inventory | Kind::Autodl => r.key == me,
                _ => false,
            };
            if ours && r.value.is_some() {
                n += usize::from(self.put_local(r.kind, &uid, &r.key, None)?);
            }
        }
        for r in self.list(Kind::Recent)? {
            let Some(v) = &r.value else { continue };
            let src = v
                .get("source_id")
                .and_then(Value::as_str)
                .unwrap_or_default();
            let mid = v
                .get("manga_id")
                .and_then(Value::as_str)
                .unwrap_or_default();
            if sources.get(src).is_some_and(|m| m.as_str() == mid) {
                n += usize::from(self.put_local(Kind::Recent, "", &r.key, None)?);
            }
        }
        Ok(n)
    }

    /// uid тайтла аккаунта с общей парой (сайт, id) — чтобы скачанный на этом
    /// ПК тайтл сразу получил тот же uid, а не задвоился до синка (D60).
    pub fn uid_for_sources(
        &self,
        sources: &BTreeMap<String, String>,
    ) -> Result<Option<String>, AccountError> {
        for t in self.list(Kind::Title)? {
            let Some(v) = &t.value else { continue };
            let theirs = meta_of(v).sources;
            if sources.iter().any(|(s, m)| theirs.get(s) == Some(m)) {
                return Ok(Some(t.scope));
            }
        }
        Ok(None)
    }
}

/// uid тайтлов, у которых есть папка в `Library/` этого устройства.
pub fn local_uids(lib: &Library) -> HashSet<String> {
    lib.titles()
        .into_iter()
        .map(|(_, m)| m.uid)
        .filter(|u| !u.is_empty())
        .collect()
}
