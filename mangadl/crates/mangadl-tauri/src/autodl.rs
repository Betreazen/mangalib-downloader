//! Автоскачка новых глав по правилам устройства (S4 §6) + уведомления (§7).
//! Два входа:
//! - подсказки серверного трекера (`tracker://hints`, S3 §6.2): по каждой —
//!   `plan_hint` → докачка ТОЛЬКО с сайта подсказки или уведомление без похода
//!   на сайт;
//! - клиентский таймер (D15): tracked-тайтлы по сайтам, которые сервер не
//!   покрывает (`TrackerStatus::covered`), раз в `trackerHours`.
//!
//! Итог пачки — одно уведомление и событие `tracker://auto` для UI.
use std::collections::HashSet;
use std::time::Duration;

use mangadl_account::devices::{self, HintPlan};
use mangadl_core::tracker::{self, TrackAction, TrackOpts};
use mangadl_core::{registry, FsStorage, Library};
use mangadl_sync::Kind;
use serde::{Deserialize, Serialize};
use tauri::{AppHandle, Emitter, Listener};

use crate::account_hub::hub;

/// Первый проход клиентского трекера после старта.
const FIRST_RUN: Duration = Duration::from_secs(60);
const DEFAULT_HOURS: u64 = 6;
/// Сколько тайтлов назвать в уведомлении, дальше «и ещё N».
const NOTE_TITLES: usize = 3;

/// Подсказка, как её шлёт AccountHub (`mangadl_account::tracker_hints::Hint`).
#[derive(Clone, Debug, Deserialize)]
struct HintIn {
    uid: String,
    source_id: String,
    new: Vec<String>,
}

/// Итог по тайтлу — для уведомления и события `tracker://auto`.
#[derive(Clone, Debug, PartialEq, Serialize)]
pub struct Outcome {
    pub uid: String,
    pub title: String,
    /// `download` — докачано `count`; `notify` — ждут `count` глав.
    pub action: &'static str,
    pub count: usize,
}

fn output_root() -> String {
    hub()
        .output_root
        .lock()
        .unwrap_or_else(|p| p.into_inner())
        .clone()
        .unwrap_or_else(crate::commands::default_output_dir_data)
}

/// Библиотека переезжает (library_move): не пишем в неё, ждём конца переноса
/// (подсказки не теряются, докачка просто откладывается).
async fn wait_library_move() {
    while crate::library_move::moving() {
        tokio::time::sleep(Duration::from_secs(2)).await;
    }
}

/// «Новые главы: Берсерк +2, Ван-Пис +1 и ещё 3» + что сделано.
pub fn note_text(outs: &[Outcome]) -> Option<(String, String)> {
    let shown: Vec<&Outcome> = outs.iter().filter(|o| o.count > 0).collect();
    if shown.is_empty() {
        return None;
    }
    let mut names: Vec<String> = shown
        .iter()
        .take(NOTE_TITLES)
        .map(|o| format!("{} +{}", o.title, o.count))
        .collect();
    if shown.len() > NOTE_TITLES {
        names.push(format!("и ещё {}", shown.len() - NOTE_TITLES));
    }
    let downloaded = shown.iter().any(|o| o.action == "download");
    let notified = shown.iter().any(|o| o.action == "notify");
    let what = match (downloaded, notified) {
        (true, false) => "скачано",
        (false, _) => "только уведомление — скачать можно в тайтле",
        (true, true) => "часть скачана, остальное — в тайтле",
    };
    Some((format!("Новые главы: {}", names.join(", ")), what.into()))
}

fn finish(app: &AppHandle, outs: Vec<Outcome>) {
    if outs.is_empty() {
        return;
    }
    let _ = app.emit("tracker://auto", &outs);
    if let Some((title, body)) = note_text(&outs) {
        let route = (outs.len() == 1).then(|| format!("title:{}", outs[0].uid));
        crate::notify::show(app, &crate::notify::Note { title, body, route });
    }
}

/// Докачка одного тайтла через трекер ядра (с нужным фильтром сайтов).
async fn check(
    root: &str,
    lib: &Library,
    dir: &str,
    action: TrackAction,
    only: &(dyn Fn(&str) -> bool + Sync),
) -> tracker::TrackReport {
    let toks = crate::account_hub::tokens();
    let make = move |id: &str| registry::create_source(id, toks.get(id).cloned());
    let storage = FsStorage::new(root);
    tracker::check_title(
        &make,
        lib,
        &storage,
        dir,
        &TrackOpts {
            action,
            only: Some(only),
        },
    )
    .await
}

async fn on_hints(app: AppHandle, hints: Vec<HintIn>) {
    wait_library_move().await;
    let Some(a) = hub().active() else { return };
    let root = output_root();
    let lib = Library::new(&root);
    let mut outs = Vec::new();
    for h in hints {
        let plan = match devices::plan_hint(&a.account, &lib, &h.uid, &h.new) {
            Ok(p) => p,
            Err(e) => {
                tracing::warn!(error = %e, uid = h.uid, "подсказка трекера не разобрана");
                continue;
            }
        };
        match plan {
            HintPlan::Skip => {}
            HintPlan::Notify { title, missing } => outs.push(Outcome {
                uid: h.uid,
                title,
                action: "notify",
                count: missing.len(),
            }),
            HintPlan::Download { title, dir } => {
                let source = h.source_id.clone();
                let rep = check(
                    &root,
                    &lib,
                    &dir,
                    TrackAction::Download,
                    &move |sid: &str| sid == source,
                )
                .await;
                if rep.downloaded > 0 {
                    crate::devices::publish_soon(&root, Some(dir));
                }
                outs.push(Outcome {
                    uid: h.uid,
                    title,
                    action: "download",
                    count: rep.downloaded,
                });
            }
        }
    }
    finish(&app, outs);
}

/// Проход клиентского трекера: tracked-тайтлы аккаунта, сайты вне покрытия
/// сервера; действие — по правилу устройства для каждого тайтла.
async fn client_pass(app: &AppHandle) {
    wait_library_move().await;
    let Some(a) = hub().active() else { return };
    let covered: HashSet<String> = match mangadl_account::tracker_hints::fetch_status(&a.client)
        .await
    {
        Ok(st) => st.covered(),
        Err(e) => {
            tracing::info!(error = %e, "статус серверного трекера недоступен — проверяю все сайты");
            HashSet::new()
        }
    };
    let root = output_root();
    let lib = Library::new(&root);
    let tracked: Vec<String> = match a.account.list(Kind::Tracked) {
        Ok(list) => list
            .into_iter()
            .filter(|r| r.value.as_ref().and_then(|v| v.as_bool()) == Some(true))
            .map(|r| r.scope)
            .collect(),
        Err(e) => {
            tracing::warn!(error = %e, "tracked не прочитаны");
            return;
        }
    };
    let mut outs = Vec::new();
    for uid in tracked {
        let Some(dir) = lib.dir_by_uid(&uid) else {
            continue;
        };
        let has_local = !mangadl_core::inventory::scan_title(&lib, &dir).is_empty();
        let mode = devices::rule(&a.account).unwrap_or_default();
        let flag = devices::title_flag(&a.account, &uid).unwrap_or(None);
        let action = mangadl_core::inventory::decide(mode, flag, has_local);
        let cov = covered.clone();
        let rep = check(&root, &lib, &dir, action, &move |sid: &str| {
            !cov.contains(sid)
        })
        .await;
        let (act, count) = match action {
            TrackAction::Download => ("download", rep.downloaded),
            TrackAction::Notify => ("notify", rep.new_chapters),
        };
        if act == "download" && rep.downloaded > 0 {
            crate::devices::publish_soon(&root, Some(dir.clone()));
        }
        outs.push(Outcome {
            uid,
            title: rep.title,
            action: act,
            count,
        });
    }
    finish(app, outs);
}

fn tracker_hours() -> u64 {
    hub()
        .active()
        .and_then(|a| a.account.settings_get().ok())
        .and_then(|s| s.get("trackerHours").and_then(|v| v.as_u64()))
        .filter(|h| (1..=48).contains(h))
        .unwrap_or(DEFAULT_HOURS)
}

pub fn init(app: &AppHandle) {
    let h = app.clone();
    app.listen_any("tracker://hints", move |ev| {
        match serde_json::from_str::<Vec<HintIn>>(ev.payload()) {
            Ok(hints) => {
                tauri::async_runtime::spawn(on_hints(h.clone(), hints));
            }
            Err(e) => tracing::warn!(error = %e, "tracker://hints: не тот формат"),
        }
    });
    let h = app.clone();
    tauri::async_runtime::spawn(async move {
        tokio::time::sleep(FIRST_RUN).await;
        loop {
            client_pass(&h).await;
            tokio::time::sleep(Duration::from_secs(tracker_hours() * 3600)).await;
        }
    });
}

#[cfg(test)]
mod tests {
    use super::*;

    fn o(title: &str, action: &'static str, count: usize) -> Outcome {
        Outcome {
            uid: title.into(),
            title: title.into(),
            action,
            count,
        }
    }

    #[test]
    fn note_text_groups_titles_and_says_what_was_done() {
        assert_eq!(note_text(&[o("Берсерк", "download", 0)]), None);
        let (t, b) = note_text(&[o("Берсерк", "download", 2)]).unwrap();
        assert_eq!(
            (t.as_str(), b.as_str()),
            ("Новые главы: Берсерк +2", "скачано")
        );
        let many = [
            o("А", "notify", 1),
            o("Б", "notify", 2),
            o("В", "download", 3),
            o("Г", "notify", 4),
            o("Д", "notify", 5),
        ];
        let (t, b) = note_text(&many).unwrap();
        assert_eq!(t, "Новые главы: А +1, Б +2, В +3, и ещё 2");
        assert_eq!(b, "часть скачана, остальное — в тайтле");
        let (_, b) = note_text(&[o("А", "notify", 1)]).unwrap();
        assert!(b.starts_with("только уведомление"));
    }

    #[test]
    fn hint_payload_parses() {
        let h: Vec<HintIn> = serde_json::from_str(
            r#"[{"uid":"u","source_id":"mangalib","manga_id":"1--x","new":["41-372"]}]"#,
        )
        .unwrap();
        assert_eq!((h[0].uid.as_str(), h[0].new.len()), ("u", 1));
    }
}
