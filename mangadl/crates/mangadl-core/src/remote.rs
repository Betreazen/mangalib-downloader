//! Удалённая скачка (S4, D19): команда «скачать на другом устройстве» и её
//! статус — записи синка `command` (пишет отправитель) и `command_state`
//! (пишет получатель). Здесь только чистая логика получателя: что делать с
//! пришедшей записью и какие главы качать. Доставка — синк S1 (спека §2).

use serde::{Deserialize, Serialize};

use crate::service;
use crate::source::{canon_key, ChapterInfo};

/// Больше глав в одной команде получатель не принимает.
pub const MAX_KEYS: usize = 5000;
/// Команда без `accepted` старше этого срока не выполняется (D46/Q-S4-6).
pub const TTL_MS: i64 = 30 * 24 * 60 * 60 * 1000;

/// Что качать: намерение, а не готовый список — получатель сам спрашивает
/// главы у сайта (команда может пролежать дни).
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(tag = "kind", rename_all = "lowercase")]
pub enum Select {
    All,
    From { chapter: String },
    Keys { keys: Vec<String> },
}

/// Значение записи `command/<id>`.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct RemoteCommand {
    pub target: String,
    pub from: String,
    pub uid: String,
    pub title: String,
    #[serde(default)]
    pub cover_url: String,
    pub source_id: String,
    pub manga_id: String,
    #[serde(default)]
    pub branch_id: Option<String>,
    pub select: Select,
    /// unix-мс, ставит отправитель.
    pub created_at: i64,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum CommandState {
    Accepted,
    Done,
    Failed,
    Cancelled,
    Expired,
}

/// Значение записи `command_state/<id>`.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct CommandStatus {
    pub state: CommandState,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub done: Option<usize>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub failed: Option<usize>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub locked: Option<usize>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub error: Option<String>,
    pub at: i64,
}

/// Что получателю сделать с командой.
#[derive(Debug, PartialEq)]
pub enum Action {
    Ignore,
    /// Поставить в очередь и записать `accepted`.
    Accept,
    /// Принята раньше, но не закончена (перезапуск) — снова в очередь.
    Resume,
    /// Отправитель отменил: убрать из очереди, если ещё не начата.
    CancelQueued,
    Expire,
    Fail(String),
}

/// Решение по паре записей. `cmd = None` — tombstone команды. `my_status` —
/// только статус, записанный ЭТИМ устройством или сервером (чужие не
/// передавать: по ним нельзя судить о своей очереди).
pub fn next_action(
    cmd: Option<&RemoteCommand>,
    my_status: Option<&CommandStatus>,
    me: &str,
    now_ms: i64,
    known_source: &dyn Fn(&str) -> bool,
) -> Action {
    let state = my_status.map(|s| s.state);
    let Some(cmd) = cmd else {
        return if state == Some(CommandState::Accepted) {
            Action::CancelQueued
        } else {
            Action::Ignore
        };
    };
    if cmd.target != me {
        return Action::Ignore;
    }
    match state {
        Some(CommandState::Accepted) => Action::Resume,
        Some(_) => Action::Ignore,
        None if now_ms - cmd.created_at > TTL_MS => Action::Expire,
        None if !known_source(&cmd.source_id) => {
            Action::Fail(format!("неизвестный источник: {}", cmd.source_id))
        }
        None if matches!(&cmd.select, Select::Keys { keys } if keys.len() > MAX_KEYS) => {
            Action::Fail(format!("в команде больше {MAX_KEYS} глав"))
        }
        None => Action::Accept,
    }
}

fn num(s: &str) -> f64 {
    s.trim().parse().unwrap_or(f64::MAX)
}

/// Главы к скачке по команде из свежего списка сайта: ветка (если задана),
/// уникальность по (том, номер), затем `select`. Пропуск уже скачанного
/// делает service (`skip_existing` получателя).
pub fn select_chapters(
    chapters: &[ChapterInfo],
    select: &Select,
    branch_id: Option<&str>,
) -> Vec<ChapterInfo> {
    let pool: Vec<ChapterInfo> = chapters
        .iter()
        .filter(|c| branch_id.is_none() || c.branch_id.as_deref() == branch_id)
        .cloned()
        .collect();
    let unique = service::unique_chapters(&pool);
    match select {
        Select::All => unique,
        Select::From { chapter } => {
            let from = num(chapter);
            unique
                .into_iter()
                .filter(|c| num(&c.number) >= from)
                .collect()
        }
        Select::Keys { keys } => {
            let want: std::collections::HashSet<String> =
                keys.iter().map(|k| canon_key(k)).collect();
            unique
                .into_iter()
                .filter(|c| want.contains(&c.key()))
                .collect()
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const ME: &str = "dev-pc";
    const NOW: i64 = 1_800_000_000_000;

    fn cmd(select: Select) -> RemoteCommand {
        RemoteCommand {
            target: ME.into(),
            from: "dev-phone".into(),
            uid: "u1".into(),
            title: "Берсерк".into(),
            cover_url: String::new(),
            source_id: "mangalib".into(),
            manga_id: "42".into(),
            branch_id: None,
            select,
            created_at: NOW - 1000,
        }
    }
    fn st(state: CommandState) -> CommandStatus {
        CommandStatus {
            state,
            done: None,
            failed: None,
            locked: None,
            error: None,
            at: NOW,
        }
    }
    fn known(id: &str) -> bool {
        id == "mangalib"
    }

    #[test]
    fn new_command_for_me_is_accepted() {
        assert_eq!(
            next_action(Some(&cmd(Select::All)), None, ME, NOW, &known),
            Action::Accept
        );
    }

    #[test]
    fn foreign_target_is_ignored() {
        let mut c = cmd(Select::All);
        c.target = "dev-laptop".into();
        assert_eq!(next_action(Some(&c), None, ME, NOW, &known), Action::Ignore);
    }

    #[test]
    fn accepted_is_resumed_and_final_is_ignored() {
        let c = cmd(Select::All);
        assert_eq!(
            next_action(Some(&c), Some(&st(CommandState::Accepted)), ME, NOW, &known),
            Action::Resume
        );
        for s in [
            CommandState::Done,
            CommandState::Failed,
            CommandState::Cancelled,
            CommandState::Expired,
        ] {
            assert_eq!(
                next_action(Some(&c), Some(&st(s)), ME, NOW, &known),
                Action::Ignore,
                "{s:?}"
            );
        }
    }

    #[test]
    fn tombstone_cancels_only_what_i_accepted() {
        assert_eq!(next_action(None, None, ME, NOW, &known), Action::Ignore);
        assert_eq!(
            next_action(None, Some(&st(CommandState::Accepted)), ME, NOW, &known),
            Action::CancelQueued
        );
        assert_eq!(
            next_action(None, Some(&st(CommandState::Done)), ME, NOW, &known),
            Action::Ignore
        );
    }

    #[test]
    fn old_unknown_and_huge_commands_are_rejected() {
        let mut old = cmd(Select::All);
        old.created_at = NOW - TTL_MS - 1;
        assert_eq!(
            next_action(Some(&old), None, ME, NOW, &known),
            Action::Expire
        );

        let mut unknown = cmd(Select::All);
        unknown.source_id = "nope".into();
        assert!(
            matches!(next_action(Some(&unknown), None, ME, NOW, &known), Action::Fail(m) if m.contains("nope"))
        );

        let huge = cmd(Select::Keys {
            keys: vec!["-1".into(); MAX_KEYS + 1],
        });
        assert!(matches!(
            next_action(Some(&huge), None, ME, NOW, &known),
            Action::Fail(_)
        ));
    }

    fn ch(vol: &str, num: &str, branch: &str) -> ChapterInfo {
        ChapterInfo {
            chapter_id: format!("{vol}/{num}/{branch}"),
            volume: vol.into(),
            number: num.into(),
            branch_id: Some(branch.into()),
            ..Default::default()
        }
    }

    #[test]
    fn select_all_from_and_keys() {
        let list = vec![
            ch("1", "1", "a"),
            ch("1", "1", "b"),
            ch("1", "2", "a"),
            ch("2", "10", "b"),
            ch("2", "10.5", "a"),
        ];
        let keys = |v: Vec<ChapterInfo>| v.iter().map(|c| c.key()).collect::<Vec<_>>();

        assert_eq!(
            keys(select_chapters(&list, &Select::All, None)),
            ["1-1", "1-2", "2-10", "2-10.5"]
        );
        assert_eq!(
            keys(select_chapters(&list, &Select::All, Some("b"))),
            ["1-1", "2-10"]
        );
        assert_eq!(
            keys(select_chapters(
                &list,
                &Select::From {
                    chapter: "10".into()
                },
                None
            )),
            ["2-10", "2-10.5"]
        );
        assert_eq!(
            keys(select_chapters(
                &list,
                &Select::Keys {
                    keys: vec!["1-2.0".into(), "9-9".into()]
                },
                None
            )),
            ["1-2"]
        );
    }

    #[test]
    fn serde_forms() {
        let v = serde_json::to_value(cmd(Select::From {
            chapter: "5".into(),
        }))
        .unwrap();
        assert_eq!(
            v["select"],
            serde_json::json!({"kind": "from", "chapter": "5"})
        );
        assert_eq!(
            serde_json::to_value(Select::All).unwrap(),
            serde_json::json!({"kind": "all"})
        );
        let s: CommandStatus =
            serde_json::from_str(r#"{"state":"done","done":40,"at":1}"#).unwrap();
        assert_eq!(s.state, CommandState::Done);
        assert_eq!(s.done, Some(40));
        assert!(!serde_json::to_string(&st(CommandState::Accepted))
            .unwrap()
            .contains("error"));
    }
}
