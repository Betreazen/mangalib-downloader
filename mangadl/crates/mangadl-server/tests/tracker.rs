//! Серверный трекер (спека S3 §4, §8.2): дедуп целей, базовая запись и новые
//! главы, отписка, здоровье сайтов, токен подписчика, статус.
mod common;

use std::time::Duration;

use common::{make_all_due, maker, put, server, track, tracker_rec, Mode, Shared};
use mangadl_server::state::Event;
use mangadl_server::tracker::{tick, Status, TrackerCfg};
use serde_json::json;

const H: i64 = 3600 * 1000;

fn cfg() -> TrackerCfg {
    TrackerCfg {
        interval_ms: 2 * H,
        gap: Duration::from_millis(1),
        batch: 30,
    }
}

/// Тик с шагом часов: записи трекера идут через LWW, а при равном
/// `updated_at` от того же устройства новая запись не применяется.
async fn run(
    srv: &mangadl_server::testkit::TestServer,
    make: &mangadl_server::tracker::MakeSource,
) -> usize {
    srv.set_now(srv.state.now_ms() + 1_000);
    tick(&srv.state, make, &cfg()).await
}

fn sites(chapters: &[(&str, &str, &[u32])]) -> Shared {
    let s = Shared::default();
    for (sid, mid, nums) in chapters {
        s.lock()
            .unwrap()
            .chapters
            .insert((sid.to_string(), mid.to_string()), nums.to_vec());
    }
    s
}

#[tokio::test]
async fn one_poll_per_target_feeds_every_subscriber() {
    let srv = server().await;
    srv.set_now(1_000);
    let users: Vec<_> = ["a@x.io", "b@x.io", "c@x.io"]
        .iter()
        .map(|e| srv.session(e, "pc"))
        .collect();
    for (i, u) in users.iter().enumerate() {
        track(&srv, &u.user_id, &format!("uid{i}"), "s1", "m1");
    }
    let s = sites(&[("s1", "m1", &[1, 2])]);
    let make = maker(&s);
    let mut rx = srv.state.events.subscribe();

    tick(&srv.state, &make, &cfg()).await; // создаёт цель, первый опрос размазан
    assert_eq!(common::targets_count(&srv), 1, "три подписчика — одна цель");
    make_all_due(&srv);
    assert_eq!(
        tick(&srv.state, &make, &cfg()).await,
        1,
        "дедуп: один вызов сайта"
    );
    for (i, u) in users.iter().enumerate() {
        let v = tracker_rec(&srv, &u.user_id, &format!("uid{i}"), "s1").expect("базовая запись");
        assert_eq!(
            (v["count"].as_u64(), v["new"].as_array().map(Vec::len)),
            (Some(2), Some(0))
        );
        assert_eq!(v["last"], "1-2");
    }
    assert!(matches!(
        rx.try_recv(),
        Ok(Event::RecordsChanged { ref device_id, .. }) if device_id == "server"
    ));

    // Вышла глава 3 → у всех new = ["1-3"].
    s.lock()
        .unwrap()
        .chapters
        .insert(("s1".into(), "m1".into()), vec![1, 2, 3]);
    srv.set_now(2_000);
    make_all_due(&srv);
    assert_eq!(tick(&srv.state, &make, &cfg()).await, 1);
    for (i, u) in users.iter().enumerate() {
        let v = tracker_rec(&srv, &u.user_id, &format!("uid{i}"), "s1").unwrap();
        assert_eq!(v["new"], json!(["1-3"]));
        assert_eq!(
            (v["count"].as_u64(), v["changed_at"].as_i64()),
            (Some(3), Some(2_000))
        );
    }
    // Не созрела — сайт не трогаем.
    assert_eq!(tick(&srv.state, &make, &cfg()).await, 0);

    // Глава пропала с сайта — запись не меняется.
    s.lock()
        .unwrap()
        .chapters
        .insert(("s1".into(), "m1".into()), vec![1, 2]);
    srv.set_now(3_000);
    make_all_due(&srv);
    tick(&srv.state, &make, &cfg()).await;
    let v = tracker_rec(&srv, &users[0].user_id, "uid0", "s1").unwrap();
    assert_eq!(v["changed_at"], 2_000);
}

#[tokio::test]
async fn untrack_writes_tombstone_and_late_subscriber_gets_baseline() {
    let srv = server().await;
    let a = srv.session("a@x.io", "pc");
    let b = srv.session("b@x.io", "pc");
    track(&srv, &a.user_id, "ua", "s1", "m1");
    track(&srv, &b.user_id, "ub", "s1", "m1");
    let s = sites(&[("s1", "m1", &[1])]);
    let make = maker(&s);
    run(&srv, &make).await;
    make_all_due(&srv);
    run(&srv, &make).await;
    assert!(tracker_rec(&srv, &b.user_id, "ub", "s1").is_some());

    // b снял галочку → tombstone ему, у a запись остаётся.
    put(&srv, &b.user_id, "tracked", "ub", "", Some(json!(false)));
    run(&srv, &make).await;
    assert!(tracker_rec(&srv, &b.user_id, "ub", "s1").is_none());
    assert!(tracker_rec(&srv, &a.user_id, "ua", "s1").is_some());

    // Новый подписчик уже опрошенной цели получает базовую запись без опроса.
    let c = srv.session("c@x.io", "pc");
    track(&srv, &c.user_id, "uc", "s1", "m1");
    let calls = s.lock().unwrap().calls.len();
    run(&srv, &make).await;
    assert_eq!(s.lock().unwrap().calls.len(), calls, "сайт не опрашивался");
    let v = tracker_rec(&srv, &c.user_id, "uc", "s1").expect("базовая запись");
    assert_eq!(
        (v["count"].as_u64(), v["new"].as_array().map(Vec::len)),
        (Some(1), Some(0))
    );

    // Отписались все → цели нет.
    put(&srv, &a.user_id, "tracked", "ua", "", None);
    put(&srv, &c.user_id, "tracked", "uc", "", Some(json!(false)));
    run(&srv, &make).await;
    assert_eq!(common::targets_count(&srv), 0);
}

#[tokio::test]
async fn three_429_take_site_down_then_single_probe() {
    let srv = server().await;
    srv.set_now(10 * H);
    let a = srv.session("a@x.io", "pc");
    for m in ["m1", "m2", "m3", "m4"] {
        track(&srv, &a.user_id, m, "s2", m);
    }
    let s = sites(&[]);
    s.lock().unwrap().mode.insert("s2".into(), Mode::TooMany);
    let make = maker(&s);
    tick(&srv.state, &make, &cfg()).await;
    make_all_due(&srv);
    assert_eq!(
        tick(&srv.state, &make, &cfg()).await,
        3,
        "после 3-го 429 очередь сайта встала"
    );

    let r: Status = srv
        .client(&a.token)
        .get("/v1/tracker/status")
        .await
        .json()
        .await
        .unwrap();
    assert_eq!(r.sites["s2"].state, "down");
    assert_eq!(r.sites["s2"].until, Some(10 * H + 6 * H));

    make_all_due(&srv);
    assert_eq!(
        tick(&srv.state, &make, &cfg()).await,
        0,
        "простой: не опрашиваем"
    );
    srv.set_now(16 * H);
    make_all_due(&srv);
    assert_eq!(
        tick(&srv.state, &make, &cfg()).await,
        1,
        "после простоя — одна проба"
    );
    let r: Status = srv
        .client(&a.token)
        .get("/v1/tracker/status")
        .await
        .json()
        .await
        .unwrap();
    assert_eq!(
        r.sites["s2"].until,
        Some(16 * H + 12 * H),
        "простой удвоился"
    );

    // Сайт ожил: проба удалась → ok, дальше обычная пачка.
    s.lock().unwrap().mode.insert("s2".into(), Mode::Ok);
    srv.set_now(28 * H);
    make_all_due(&srv);
    assert_eq!(tick(&srv.state, &make, &cfg()).await, 1);
    make_all_due(&srv);
    assert_eq!(tick(&srv.state, &make, &cfg()).await, 4);
    let r: Status = srv
        .client(&a.token)
        .get("/v1/tracker/status")
        .await
        .json()
        .await
        .unwrap();
    assert_eq!(
        (r.sites["s2"].state.as_str(), r.sites["s2"].until),
        ("ok", None)
    );
}

#[tokio::test]
async fn bridge_site_is_left_to_clients() {
    let srv = server().await;
    let a = srv.session("a@x.io", "pc");
    track(&srv, &a.user_id, "u1", "nm", "m1");
    track(&srv, &a.user_id, "u2", "nm", "m2");
    let s = sites(&[]);
    s.lock().unwrap().mode.insert("nm".into(), Mode::Bridge);
    let make = maker(&s);
    tick(&srv.state, &make, &cfg()).await;
    make_all_due(&srv);
    assert_eq!(tick(&srv.state, &make, &cfg()).await, 1);
    make_all_due(&srv);
    assert_eq!(
        tick(&srv.state, &make, &cfg()).await,
        0,
        "client — больше не трогаем"
    );
    let r: Status = srv
        .client(&a.token)
        .get("/v1/tracker/status")
        .await
        .json()
        .await
        .unwrap();
    assert_eq!(r.sites["nm"].state, "client");
}

#[tokio::test]
async fn poll_uses_subscriber_site_token() {
    let srv = server().await;
    let a = srv.session("a@x.io", "pc");
    let b = srv.session("b@x.io", "pc");
    track(&srv, &a.user_id, "ua", "s1", "m1");
    track(&srv, &b.user_id, "ub", "s1", "m1");
    // Токен есть только у b — опрос идёт с ним.
    let blob = srv.state.cipher.encrypt(br#"{"token":"tok-b"}"#).unwrap();
    {
        let c = srv.state.db.lock();
        c.execute(
            "INSERT INTO records(user_id, kind, scope, key, value, updated_at, device, seq)
             VALUES (?1,'site_token','','s1',?2,1,'dev',100)",
            (&b.user_id, blob),
        )
        .unwrap();
    }
    let s = sites(&[("s1", "m1", &[1])]);
    let make = maker(&s);
    tick(&srv.state, &make, &cfg()).await;
    make_all_due(&srv);
    tick(&srv.state, &make, &cfg()).await;
    assert_eq!(s.lock().unwrap().calls[0].3.as_deref(), Some("tok-b"));
}

#[tokio::test]
async fn status_needs_session_and_admin_report_lists_sites() {
    let srv = server().await;
    assert_eq!(
        srv.client("bad").get("/v1/tracker/status").await.status(),
        401
    );
    let a = srv.session("a@x.io", "pc");
    track(&srv, &a.user_id, "u1", "s1", "m1");
    let make = maker(&sites(&[("s1", "m1", &[1])]));
    tick(&srv.state, &make, &cfg()).await;
    let report = mangadl_server::tracker::admin_report(&srv.state.db.lock()).unwrap();
    assert!(
        report
            .lines()
            .any(|l| l.starts_with("s1") && l.contains("ok")),
        "{report}"
    );
}
