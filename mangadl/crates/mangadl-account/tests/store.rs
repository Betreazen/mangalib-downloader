//! Локальная БД аккаунта: put_local, outbox, LWW, алиасы.
use mangadl_account::Account;
use mangadl_sync::{Alias, Kind, Record};
use serde_json::json;

fn acc(dir: &std::path::Path) -> Account {
    Account::open(dir, "dev-a").unwrap()
}

#[test]
fn local_put_goes_to_outbox_and_is_monotonic() {
    let tmp = tempfile::tempdir().unwrap();
    let a = acc(tmp.path());
    assert!(a
        .put_local(Kind::Tracked, "u1", "", Some(json!(true)))
        .unwrap());
    assert!(
        !a.put_local(Kind::Tracked, "u1", "", Some(json!(true)))
            .unwrap(),
        "то же значение — no-op"
    );
    let t1 = a.get(Kind::Tracked, "u1", "").unwrap().unwrap().updated_at;
    a.put_local(Kind::Tracked, "u1", "", Some(json!(false)))
        .unwrap();
    let t2 = a.get(Kind::Tracked, "u1", "").unwrap().unwrap().updated_at;
    assert!(t2 > t1, "вторая правка в ту же мс всё равно новее");
    assert_eq!(a.pending().unwrap(), 1);
}

#[test]
fn outbox_survives_reopen_and_ack_keeps_changed_rows() {
    let tmp = tempfile::tempdir().unwrap();
    {
        let a = acc(tmp.path());
        a.put_local(Kind::Read, "u1", "1-1", Some(json!({})))
            .unwrap();
    }
    let a = acc(tmp.path());
    let sent = a.take_outbox(500).unwrap();
    assert_eq!(sent.len(), 1);
    a.put_local(Kind::Read, "u1", "1-1", None).unwrap();
    a.ack_outbox(&sent).unwrap();
    assert_eq!(
        a.pending().unwrap(),
        1,
        "строка не снята: значение уже другое"
    );
    let again = a.take_outbox(500).unwrap();
    a.ack_outbox(&again).unwrap();
    assert_eq!(a.pending().unwrap(), 0);
}

#[test]
fn merge_in_respects_lww_and_aliases_move_records() {
    let tmp = tempfile::tempdir().unwrap();
    let a = acc(tmp.path());
    a.put_local(Kind::Read, "new", "1-1", Some(json!({})))
        .unwrap();
    let foreign = Record {
        kind: Kind::Tracked,
        scope: "u".into(),
        key: "".into(),
        value: Some(json!(true)),
        updated_at: 1,
        device: "x".into(),
    };
    assert!(a.merge_in(&foreign, false).unwrap());
    assert!(!a.merge_in(&foreign, false).unwrap());
    a.apply_aliases(&[Alias {
        from: "new".into(),
        to: "old".into(),
    }])
    .unwrap();
    assert!(
        a.get(Kind::Read, "new", "1-1").unwrap().is_some(),
        "чтение по старому uid идёт по алиасу"
    );
    assert_eq!(a.scope_records("old").unwrap().len(), 1);
    assert_eq!(a.resolve_uid("new").unwrap(), "old");
    a.put_local(
        Kind::Progress,
        "new",
        "",
        Some(json!({"chapter": "1-1", "page": 1})),
    )
    .unwrap();
    assert_eq!(
        a.scope_records("old").unwrap().len(),
        2,
        "запись по старому uid ложится по алиасу"
    );
}
