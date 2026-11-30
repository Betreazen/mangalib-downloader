//! Устройства на стороне клиента (S4, спека §3–§6): инвентарь, правила
//! автоскачки и удалённые команды поверх записей аккаунта. Чистая логика над
//! `&Account` — её зовут IPC в mangadl-tauri и device-sim. Файл ведёт S4.
use std::collections::{BTreeMap, HashMap};

use mangadl_core::inventory::{self, AutoMode, Inventory};
use mangadl_core::remote::{next_action, Action, CommandState, CommandStatus, RemoteCommand};
use mangadl_core::Library;
use mangadl_sync::{Kind, Record};
use serde::{Deserialize, Serialize};
use serde_json::Value;

use crate::{Account, AccountError};

/// Автор статусов, которые пишет сам сервер (хук отзыва S4).
const SERVER_DEVICE: &str = "server";

type R<T> = Result<T, AccountError>;

pub fn to_value<T: Serialize>(v: &T) -> Value {
    serde_json::to_value(v).unwrap_or(Value::Null)
}

fn parse<T: for<'de> Deserialize<'de>>(r: &Record) -> Option<T> {
    r.value
        .as_ref()
        .and_then(|v| serde_json::from_value(v.clone()).ok())
}

// ---------- инвентарь ----------

/// Сверить главы на диске с записями `inventory` этого устройства и записать
/// разницу (спека §3.2). `only` — один тайтл (после скачки), иначе вся
/// библиотека: тайтлы, пропавшие с диска, получают tombstone.
pub fn publish(acc: &Account, lib: &Library, only: Option<&str>) -> R<usize> {
    let me = acc.device_id().to_string();
    let titles: Vec<(String, mangadl_core::MangaMeta)> = match only {
        Some(dir) => lib
            .read_meta(dir)
            .map(|m| vec![(dir.to_string(), m)])
            .unwrap_or_default(),
        None => lib.titles(),
    };
    let mut disk: BTreeMap<String, (Inventory, mangadl_core::MangaMeta)> = BTreeMap::new();
    for (dir, meta) in titles {
        let inv = inventory::scan_title(lib, &dir);
        if !meta.uid.is_empty() && !inv.is_empty() {
            disk.insert(meta.uid.clone(), (inv, meta));
        }
    }
    let mine: BTreeMap<String, Option<Inventory>> = acc
        .list(Kind::Inventory)?
        .into_iter()
        .filter(|r| r.key == me)
        .map(|r| (r.scope.clone(), parse(&r)))
        .collect();
    let mut changed = 0;
    for (uid, (inv, meta)) in &disk {
        if mine.get(uid).and_then(Option::as_ref) != Some(inv) {
            // Запись title (имя, обложка) — чтобы другие устройства показали
            // тайтл, который лежит только здесь. Не изменилась — no-op.
            acc.put_title(meta)?;
            changed +=
                usize::from(acc.put_local(Kind::Inventory, uid, &me, Some(to_value(inv)))?);
        }
    }
    if only.is_none() {
        for (uid, inv) in &mine {
            if inv.is_some() && !disk.contains_key(uid) {
                changed += usize::from(acc.put_local(Kind::Inventory, uid, &me, None)?);
            }
        }
    }
    Ok(changed)
}

#[derive(Clone, Debug, PartialEq, Serialize)]
pub struct InvEntry {
    pub device_id: String,
    pub this_device: bool,
    pub count: usize,
    pub label: String,
    /// Из записи `title` того же uid — «Моё» показывает и тайтлы, лежащие
    /// только на другом устройстве (запрос S2). Пусто, если записи нет.
    pub title: String,
    pub cover_url: String,
}

#[derive(Clone, Debug, PartialEq, Serialize)]
pub struct InvDetail {
    #[serde(flatten)]
    pub entry: InvEntry,
    /// Отрезки номеров для полос «Где лежит».
    pub segments: Vec<[u32; 2]>,
    /// Ключи глав — статусы «на телефоне» в «Точнее».
    pub keys: Vec<String>,
}

fn entry(me: &str, device_id: &str, inv: &Inventory, meta: &(String, String)) -> InvEntry {
    InvEntry {
        device_id: device_id.into(),
        this_device: device_id == me,
        count: inv.count,
        label: inv.label(),
        title: meta.0.clone(),
        cover_url: meta.1.clone(),
    }
}

/// (название, обложка) тайтла из записи `title` аккаунта.
fn title_meta(acc: &Account, uid: &str) -> R<(String, String)> {
    let v = acc.get(Kind::Title, uid, "")?.and_then(|r| r.value);
    let field = |k: &str| {
        v.as_ref()
            .and_then(|v| v[k].as_str())
            .unwrap_or_default()
            .to_string()
    };
    Ok((field("title"), field("cover_url")))
}

/// uid → устройства с главами (без отозванных: их записи — tombstones).
pub fn inventory_map(acc: &Account) -> R<BTreeMap<String, Vec<InvEntry>>> {
    let me = acc.device_id();
    let mut out: BTreeMap<String, Vec<InvEntry>> = BTreeMap::new();
    let mut metas: HashMap<String, (String, String)> = HashMap::new();
    for r in acc.list(Kind::Inventory)? {
        if let Some(inv) = parse::<Inventory>(&r).filter(|i| !i.is_empty()) {
            if !metas.contains_key(&r.scope) {
                metas.insert(r.scope.clone(), title_meta(acc, &r.scope)?);
            }
            let e = entry(me, &r.key, &inv, &metas[&r.scope]);
            out.entry(r.scope.clone()).or_default().push(e);
        }
    }
    Ok(out)
}

pub fn inventory_of(acc: &Account, uid: &str) -> R<Vec<InvDetail>> {
    let me = acc.device_id();
    let meta = title_meta(acc, uid)?;
    Ok(acc
        .scope_records(uid)?
        .into_iter()
        .filter(|r| r.kind == Kind::Inventory)
        .filter_map(|r| {
            let inv = parse::<Inventory>(&r).filter(|i| !i.is_empty())?;
            Some(InvDetail {
                entry: entry(me, &r.key, &inv, &meta),
                segments: inv.segments(),
                keys: inv.keys().into_iter().collect(),
            })
        })
        .collect())
}

// ---------- правила автоскачки ----------

#[derive(Deserialize, Serialize)]
pub struct RuleValue {
    pub mode: AutoMode,
}

#[derive(Deserialize, Serialize)]
pub struct FlagValue {
    pub on: bool,
}

pub fn rule(acc: &Account) -> R<AutoMode> {
    let r = acc.get(Kind::AutodlRule, "", acc.device_id())?;
    Ok(r.and_then(|r| parse::<RuleValue>(&r))
        .map_or(AutoMode::All, |v| v.mode))
}

pub fn title_flag(acc: &Account, uid: &str) -> R<Option<bool>> {
    let r = acc.get(Kind::Autodl, uid, acc.device_id())?;
    Ok(r.and_then(|r| parse::<FlagValue>(&r)).map(|v| v.on))
}

// ---------- подсказки серверного трекера (S3 §6.2) ----------

/// Что делать устройству с новыми главами тайтла (спека §6).
#[derive(Clone, Debug, PartialEq)]
pub enum HintPlan {
    /// Всё уже на диске — молчим.
    Skip,
    /// Только уведомить: каких глав из подсказки нет на диске.
    Notify { title: String, missing: Vec<String> },
    /// Докачать с сайта подсказки (папка тайтла на этом устройстве).
    Download { title: String, dir: String },
}

/// Имя тайтла: manga.json на диске, иначе запись `title` аккаунта, иначе uid.
fn title_name(acc: &Account, lib: &Library, uid: &str, dir: Option<&str>) -> R<String> {
    if let Some(m) = dir.and_then(|d| lib.read_meta(d)) {
        return Ok(m.title);
    }
    let r = acc.get(Kind::Title, uid, "")?;
    Ok(r.and_then(|r| r.value)
        .and_then(|v| v["title"].as_str().map(String::from))
        .unwrap_or_else(|| uid.to_string()))
}

/// Решение по подсказке: правило устройства + галочка тайтла + есть ли главы
/// на диске → `decide`. Без папки тайтла качать некуда — только уведомление.
pub fn plan_hint(acc: &Account, lib: &Library, uid: &str, new: &[String]) -> R<HintPlan> {
    let dir = lib.dir_by_uid(uid);
    let has_local = dir
        .as_deref()
        .is_some_and(|d| !inventory::scan_title(lib, d).is_empty());
    let title = title_name(acc, lib, uid, dir.as_deref())?;
    let missing = match dir.as_deref() {
        Some(d) => mangadl_core::tracker::pending_from_hint(lib, d, new),
        None => new.to_vec(),
    };
    if missing.is_empty() {
        return Ok(HintPlan::Skip);
    }
    let action = inventory::decide(rule(acc)?, title_flag(acc, uid)?, has_local);
    Ok(match (action, dir) {
        (mangadl_core::tracker::TrackAction::Download, Some(dir)) => {
            HintPlan::Download { title, dir }
        }
        _ => HintPlan::Notify { title, missing },
    })
}

// ---------- удалённые команды ----------

/// Команда, которую фронт ставит в очередь с подписью «с <устройства>».
#[derive(Clone, Debug, PartialEq, Serialize)]
pub struct Incoming {
    pub id: String,
    pub command: RemoteCommand,
}

#[derive(Debug, PartialEq)]
pub enum Out {
    Queue(Box<Incoming>),
    Cancel(String),
}

pub fn status(acc: &Account, id: &str, state: CommandState, error: Option<String>) -> R<()> {
    let st = CommandStatus {
        state,
        done: None,
        failed: None,
        locked: None,
        error,
        at: acc.now_ms(),
    };
    acc.put_local(Kind::CommandState, "", id, Some(to_value(&st)))?;
    Ok(())
}

/// Свои статусы (и статусы сервера) по id: чужие по спеке не передаются в
/// `next_action` (по ним нельзя судить о своей очереди).
pub fn my_statuses(acc: &Account) -> R<HashMap<String, CommandStatus>> {
    let me = acc.device_id();
    Ok(acc
        .list(Kind::CommandState)?
        .into_iter()
        .filter(|r| r.device == me || r.device == SERVER_DEVICE)
        .filter_map(|r| parse::<CommandStatus>(&r).map(|s| (r.key.clone(), s)))
        .collect())
}

/// Разобрать все команды после синка: принять новые, возобновить начатые,
/// отменить отозванные, пометить просроченные и битые (спека §4.2).
pub fn process(acc: &Account, known_source: &dyn Fn(&str) -> bool) -> R<Vec<Out>> {
    let me = acc.device_id().to_string();
    let now = acc.now_ms();
    let commands: HashMap<String, Option<RemoteCommand>> = acc
        .list(Kind::Command)?
        .into_iter()
        .map(|r| (r.key.clone(), parse(&r)))
        .collect();
    let statuses = my_statuses(acc)?;
    let mut out = Vec::new();
    for (id, cmd) in &commands {
        match next_action(cmd.as_ref(), statuses.get(id), &me, now, known_source) {
            Action::Ignore => {}
            Action::Accept | Action::Resume => {
                if !statuses.contains_key(id) {
                    status(acc, id, CommandState::Accepted, None)?;
                }
                if let Some(c) = cmd {
                    out.push(Out::Queue(Box::new(Incoming {
                        id: id.clone(),
                        command: c.clone(),
                    })));
                }
            }
            Action::CancelQueued => out.push(Out::Cancel(id.clone())),
            Action::Expire => status(acc, id, CommandState::Expired, None)?,
            Action::Fail(e) => status(acc, id, CommandState::Failed, Some(e))?,
        }
    }
    Ok(out)
}

/// Принятые этим устройством и не законченные — фронт берёт их при
/// монтировании (очередь живёт в памяти фронта, D18).
pub fn pending(acc: &Account) -> R<Vec<Incoming>> {
    let me = acc.device_id();
    let statuses = my_statuses(acc)?;
    Ok(acc
        .list(Kind::Command)?
        .into_iter()
        .filter(|r| {
            statuses
                .get(&r.key)
                .is_some_and(|s| s.state == CommandState::Accepted)
        })
        .filter_map(|r| {
            let command: RemoteCommand = parse(&r)?;
            (command.target == me).then_some(Incoming { id: r.key, command })
        })
        .collect())
}

/// Моя отправленная команда и её статус у получателя.
#[derive(Clone, Debug, PartialEq, Serialize)]
pub struct Sent {
    pub id: String,
    pub command: RemoteCommand,
    pub status: Option<CommandStatus>,
}

pub fn sent(acc: &Account, uid: Option<&str>) -> R<Vec<Sent>> {
    let me = acc.device_id();
    let states: HashMap<String, CommandStatus> = acc
        .list(Kind::CommandState)?
        .into_iter()
        .filter_map(|r| parse::<CommandStatus>(&r).map(|s| (r.key.clone(), s)))
        .collect();
    let mut out: Vec<Sent> = acc
        .list(Kind::Command)?
        .into_iter()
        .filter_map(|r| {
            let c: RemoteCommand = parse(&r)?;
            (c.from == me && uid.is_none_or(|u| c.uid == u)).then(|| Sent {
                status: states.get(&r.key).cloned(),
                id: r.key,
                command: c,
            })
        })
        .collect();
    out.sort_by_key(|s| std::cmp::Reverse(s.command.created_at));
    Ok(out)
}

/// Мои команды, которые получатель закончил, а я ещё не показал (мета —
/// локальная, не синхронизируется): уведомление «Ноутбук скачал…».
pub fn finished_unseen(acc: &Account) -> R<Vec<Sent>> {
    let mut out = Vec::new();
    for s in sent(acc, None)? {
        let done = s
            .status
            .as_ref()
            .is_some_and(|st| matches!(st.state, CommandState::Done | CommandState::Failed));
        let key = format!("s4.notified.{}", s.id);
        if done && acc.meta_get(&key)?.is_none() {
            acc.meta_set(&key, "1")?;
            out.push(s);
        }
    }
    Ok(out)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::Account;
    use serde_json::json;

    fn acc(dir: &std::path::Path, me: &str) -> Account {
        Account::open(dir, me).unwrap()
    }

    fn mk_title(lib: &Library, dir: &str, uid: &str, chapters: &[&str]) {
        let t = lib.title_dir(dir);
        for ch in chapters {
            std::fs::create_dir_all(t.join(ch)).unwrap();
            std::fs::write(t.join(ch).join("001.jpg"), b"x").unwrap();
        }
        let meta = json!({"version": 1, "uid": uid, "title": dir, "norm_title": dir,
                          "sources": {}, "cover_url": ""});
        std::fs::write(t.join("manga.json"), meta.to_string()).unwrap();
    }

    fn cmd(target: &str, from: &str, created_at: i64) -> Value {
        json!({"target": target, "from": from, "uid": "u1", "title": "Берсерк",
               "source_id": "mangalib", "manga_id": "1", "select": {"kind": "all"},
               "created_at": created_at})
    }

    fn rec(kind: Kind, key: &str, value: Option<Value>, device: &str) -> Record {
        Record {
            kind,
            scope: String::new(),
            key: key.into(),
            value,
            updated_at: 10,
            device: device.into(),
        }
    }

    #[test]
    fn publish_writes_changes_only_and_tombstones_gone_titles() {
        let tmp = tempfile::tempdir().unwrap();
        let a = acc(&tmp.path().join("acc"), "pc");
        let lib = Library::new(tmp.path().join("out"));
        mk_title(&lib, "Берсерк", "u1", &["Глава 1", "Глава 2"]);
        mk_title(&lib, "Без uid", "", &["Глава 1"]);

        assert_eq!(publish(&a, &lib, None).unwrap(), 1);
        assert_eq!(
            publish(&a, &lib, None).unwrap(),
            0,
            "повтор без изменений — no-op"
        );
        a.put_local(
            Kind::Title,
            "u1",
            "",
            Some(json!({"title": "Берсерк", "cover_url": "https://c/1.jpg"})),
        )
        .unwrap();
        let map = inventory_map(&a).unwrap();
        assert_eq!(map["u1"][0].label, "гл. 1–2");
        assert_eq!(
            (map["u1"][0].title.as_str(), map["u1"][0].cover_url.as_str()),
            ("Берсерк", "https://c/1.jpg")
        );
        assert_eq!(inventory_of(&a, "u1").unwrap()[0].entry.title, "Берсерк");
        assert!(map["u1"][0].this_device);

        std::fs::remove_dir_all(lib.title_dir("Берсерк")).unwrap();
        assert_eq!(publish(&a, &lib, None).unwrap(), 1);
        assert!(
            inventory_map(&a).unwrap().is_empty(),
            "пропавший тайтл — tombstone"
        );
    }

    #[test]
    fn process_accepts_mine_once_and_ignores_foreign() {
        let tmp = tempfile::tempdir().unwrap();
        let a = acc(tmp.path(), "pc");
        let now = a.now_ms();
        a.merge_in(
            &rec(Kind::Command, "c1", Some(cmd("pc", "phone", now)), "phone"),
            false,
        )
        .unwrap();
        a.merge_in(
            &rec(
                Kind::Command,
                "c2",
                Some(cmd("laptop", "phone", now)),
                "phone",
            ),
            false,
        )
        .unwrap();

        let out = process(&a, &|_| true).unwrap();
        assert!(
            matches!(&out[..], [Out::Queue(i)] if i.id == "c1"),
            "{out:?}"
        );
        let st = a.get(Kind::CommandState, "", "c1").unwrap().unwrap();
        assert_eq!(st.value.unwrap()["state"], "accepted");
        assert!(a.get(Kind::CommandState, "", "c2").unwrap().is_none());

        // Перезапуск: принятая, но не законченная — снова в очередь (Resume).
        let again = process(&a, &|_| true).unwrap();
        assert!(matches!(&again[..], [Out::Queue(i)] if i.id == "c1"));
        assert_eq!(
            pending(&a)
                .unwrap()
                .iter()
                .map(|i| i.id.as_str())
                .collect::<Vec<_>>(),
            ["c1"]
        );
    }

    #[test]
    fn process_marks_expired_failed_and_cancels_tombstoned() {
        let tmp = tempfile::tempdir().unwrap();
        let a = acc(tmp.path(), "pc");
        let now = a.now_ms();
        let old = now - mangadl_core::remote::TTL_MS - 1;
        a.merge_in(
            &rec(Kind::Command, "old", Some(cmd("pc", "phone", old)), "phone"),
            false,
        )
        .unwrap();
        let mut bad = cmd("pc", "phone", now);
        bad["source_id"] = json!("nope");
        a.merge_in(&rec(Kind::Command, "bad", Some(bad), "phone"), false)
            .unwrap();
        // Принятая мной, потом отменённая отправителем.
        a.merge_in(&rec(Kind::Command, "gone", None, "phone"), false)
            .unwrap();
        a.merge_in(
            &rec(
                Kind::CommandState,
                "gone",
                Some(json!({"state": "accepted", "at": 1})),
                "pc",
            ),
            false,
        )
        .unwrap();

        let out = process(&a, &|id| id == "mangalib").unwrap();
        assert_eq!(out, vec![Out::Cancel("gone".into())]);
        let state = |id: &str| {
            a.get(Kind::CommandState, "", id)
                .unwrap()
                .unwrap()
                .value
                .unwrap()
        };
        assert_eq!(state("old")["state"], "expired");
        assert_eq!(state("bad")["state"], "failed");
        assert!(state("bad")["error"].as_str().unwrap().contains("nope"));
    }

    #[test]
    fn sender_sees_status_and_is_notified_once() {
        let tmp = tempfile::tempdir().unwrap();
        let a = acc(tmp.path(), "phone");
        let now = a.now_ms();
        a.put_local(Kind::Command, "", "c1", Some(cmd("pc", "phone", now)))
            .unwrap();
        assert_eq!(sent(&a, Some("u1")).unwrap()[0].status, None);
        assert!(finished_unseen(&a).unwrap().is_empty());

        a.merge_in(
            &rec(
                Kind::CommandState,
                "c1",
                Some(json!({"state": "done", "done": 40, "at": 2})),
                "pc",
            ),
            false,
        )
        .unwrap();
        let f = finished_unseen(&a).unwrap();
        assert_eq!(f.len(), 1);
        assert_eq!(f[0].status.as_ref().unwrap().done, Some(40));
        assert!(
            finished_unseen(&a).unwrap().is_empty(),
            "уведомление один раз"
        );
        assert!(sent(&a, Some("другой")).unwrap().is_empty());
    }

    #[test]
    fn plan_hint_follows_rule_flag_and_disk() {
        let tmp = tempfile::tempdir().unwrap();
        let a = acc(&tmp.path().join("acc"), "pc");
        let lib = Library::new(tmp.path().join("out"));
        mk_title(&lib, "Берсерк", "u1", &["Глава 1"]);
        let new = |k: &[&str]| k.iter().map(|s| s.to_string()).collect::<Vec<_>>();

        // Правило all (по умолчанию) + тайтл на диске → качать.
        assert!(
            matches!(plan_hint(&a, &lib, "u1", &new(&["-2"])).unwrap(), HintPlan::Download { dir, .. } if dir == "Берсерк")
        );
        // Уже скачанное — молчим.
        assert_eq!(
            plan_hint(&a, &lib, "u1", &new(&["-1"])).unwrap(),
            HintPlan::Skip
        );
        // notify → только уведомление о недостающих.
        a.put_local(Kind::AutodlRule, "", "pc", Some(json!({"mode": "notify"})))
            .unwrap();
        assert_eq!(
            plan_hint(&a, &lib, "u1", &new(&["-1", "-2"])).unwrap(),
            HintPlan::Notify {
                title: "Берсерк".into(),
                missing: vec!["-2".into()]
            }
        );
        // selected: тайтл с главами на диске качается, явная галочка «нет» — уведомить.
        a.put_local(
            Kind::AutodlRule,
            "",
            "pc",
            Some(json!({"mode": "selected"})),
        )
        .unwrap();
        assert!(matches!(
            plan_hint(&a, &lib, "u1", &new(&["-2"])).unwrap(),
            HintPlan::Download { .. }
        ));
        a.put_local(Kind::Autodl, "u1", "pc", Some(json!({"on": false})))
            .unwrap();
        assert!(matches!(
            plan_hint(&a, &lib, "u1", &new(&["-2"])).unwrap(),
            HintPlan::Notify { .. }
        ));
        // Тайтла нет на устройстве — только уведомление, имя из записи title.
        a.put_local(Kind::Title, "u9", "", Some(json!({"title": "Ван-Пис"})))
            .unwrap();
        a.put_local(Kind::AutodlRule, "", "pc", Some(json!({"mode": "all"})))
            .unwrap();
        assert_eq!(
            plan_hint(&a, &lib, "u9", &new(&["-7"])).unwrap(),
            HintPlan::Notify {
                title: "Ван-Пис".into(),
                missing: vec!["-7".into()]
            }
        );
    }

    #[test]
    fn rule_and_flag_defaults() {
        let tmp = tempfile::tempdir().unwrap();
        let a = acc(tmp.path(), "pc");
        assert_eq!(rule(&a).unwrap(), AutoMode::All);
        a.put_local(
            Kind::AutodlRule,
            "",
            "pc",
            Some(json!({"mode": "selected"})),
        )
        .unwrap();
        assert_eq!(rule(&a).unwrap(), AutoMode::Selected);
        assert_eq!(title_flag(&a, "u1").unwrap(), None);
        a.put_local(Kind::Autodl, "u1", "pc", Some(json!({"on": false})))
            .unwrap();
        assert_eq!(title_flag(&a, "u1").unwrap(), Some(false));
        // Чужое правило не считается своим.
        a.merge_in(
            &Record {
                kind: Kind::AutodlRule,
                scope: String::new(),
                key: "phone".into(),
                value: Some(json!({"mode": "notify"})),
                updated_at: 99,
                device: "phone".into(),
            },
            false,
        )
        .unwrap();
        assert_eq!(rule(&a).unwrap(), AutoMode::Selected);
    }
}
