//! Симулятор серверного трекера (спека S3 §8.3): много пользователей против
//! фейковых сайтов, виртуальное время. Проверяет дедуп, интервал 2 ч ± 20 %,
//! паузу ≥ 1 с между вызовами сайта, доставку новых глав каждому подписчику,
//! «бунтующий» сайт (429 → down → проба) и сайт, которому нужен мост.
mod common;

use std::collections::{BTreeMap, HashMap};
use std::time::Duration;

use common::{maker, server, track, tracker_rec, Mode, Shared};
use mangadl_server::tracker::{tick, TrackerCfg};
use tokio::time::Instant;

const H: i64 = 3600 * 1000;
const USERS: usize = 50;
const PER_USER: usize = 100;
const POOL: usize = 400;
/// Сайты 0..=3 обычные, 4 — с 6-го часа отвечает 429, 5 — нужен мост.
const SITES: usize = 6;
const REBEL: &str = "site4";
const BRIDGE: &str = "site5";
/// Шаг виртуального времени между тиками (в бою — 30 с; крупнее, чтобы
/// прогон шёл секунды: интервал опроса 2 ч, точность 5 мин достаточна).
const STEP: Duration = Duration::from_secs(300);

fn site_of(t: usize) -> String {
    format!("site{}", t % SITES)
}

#[tokio::test(start_paused = true)]
async fn day_of_tracking_fifty_users() {
    let srv = server().await;
    let t0 = 1_000 * H;
    srv.set_now(t0);
    let cfg = TrackerCfg {
        interval_ms: 2 * H,
        gap: Duration::from_secs(1),
        batch: 30,
    };

    // Пул тайтлов: по 10 глав; пользователь отслеживает 100 из 400 (со сдвигом —
    // тайтлы пересекаются, на этом и проверяется дедуп).
    let sites = Shared::default();
    for t in 0..POOL {
        sites
            .lock()
            .unwrap()
            .chapters
            .insert((site_of(t), format!("m{t}")), (1..=10).collect());
    }
    sites
        .lock()
        .unwrap()
        .mode
        .insert(BRIDGE.into(), Mode::Bridge);
    let mut subs: HashMap<usize, Vec<(String, String)>> = HashMap::new();
    for u in 0..USERS {
        let s = srv.session(&format!("u{u}@x.io"), "pc");
        for k in 0..PER_USER {
            let t = (u * 7 + k) % POOL;
            let uid = format!("u{u}-t{t}");
            track(&srv, &s.user_id, &uid, &site_of(t), &format!("m{t}"));
            subs.entry(t).or_default().push((s.user_id.clone(), uid));
        }
    }
    let make = maker(&sites);
    let start = Instant::now();
    let fresh: Vec<usize> = (0..POOL).step_by(8).filter(|t| t % SITES < 4).collect();

    let mut hour6_done = false;
    while start.elapsed() < Duration::from_secs(24 * 3600) {
        let elapsed = start.elapsed().as_millis() as i64;
        srv.set_now(t0 + elapsed);
        if !hour6_done && elapsed >= 6 * H {
            hour6_done = true;
            let mut s = sites.lock().unwrap();
            s.mode.insert(REBEL.into(), Mode::TooMany);
            for t in &fresh {
                s.chapters
                    .get_mut(&(site_of(*t), format!("m{t}")))
                    .unwrap()
                    .push(11);
            }
        }
        tick(&srv.state, &make, &cfg).await;
        tokio::time::sleep(STEP).await;
    }

    let s = sites.lock().unwrap();
    let mut per_target: BTreeMap<(String, String), Vec<Instant>> = BTreeMap::new();
    let mut per_site: BTreeMap<String, Vec<Instant>> = BTreeMap::new();
    for (sid, mid, at, _) in &s.calls {
        per_target
            .entry((sid.clone(), mid.clone()))
            .or_default()
            .push(*at);
        per_site.entry(sid.clone()).or_default().push(*at);
    }

    // Пауза ≥ 1 с между вызовами одного сайта.
    let mut min_gap = Duration::MAX;
    for at in per_site.values_mut() {
        at.sort();
        for w in at.windows(2) {
            min_gap = min_gap.min(w[1] - w[0]);
        }
    }
    assert!(
        min_gap >= Duration::from_secs(1),
        "минимальный зазор {min_gap:?}"
    );

    // Интервал 2 ч ± 20 %: у здоровых сайтов 8–16 опросов цели, в среднем 11–13;
    // всего вызовов — по целям, а не по подписчикам (дедуп).
    let healthy: Vec<_> = per_target
        .iter()
        .filter(|((sid, _), _)| sid != REBEL && sid != BRIDGE)
        .collect();
    let counts: Vec<usize> = healthy.iter().map(|(_, v)| v.len()).collect();
    let mean = counts.iter().sum::<usize>() as f64 / counts.len() as f64;
    assert!(
        counts.iter().all(|c| (8..=16).contains(c)),
        "опросов на цель: {counts:?}"
    );
    assert!(
        (11.0..=13.0).contains(&mean),
        "в среднем {mean:.2} опросов на цель"
    );
    // Без дедупа вызовов было бы ≈ подписки × 12; с ним — цели × 12.
    let subscriptions: usize = subs.values().map(Vec::len).sum();
    let healthy_calls: usize = counts.iter().sum();
    assert!(
        healthy_calls < subscriptions,
        "дедуп: {healthy_calls} вызовов на {subscriptions} подписок"
    );

    // Новая глава дошла до каждого подписчика.
    for t in &fresh {
        for (user, uid) in &subs[t] {
            let v = tracker_rec(&srv, user, uid, &site_of(*t)).expect("запись tracker");
            assert_eq!(v["count"], 11, "{uid}");
            assert_eq!(v["new"], serde_json::json!(["1-11"]), "{uid}");
        }
    }

    // Бунтарь: после 6-го часа — три 429, простой 6 ч, проба, простой 12 ч.
    let rebel: Vec<i64> = per_site[REBEL]
        .iter()
        .map(|at| (*at - start).as_millis() as i64)
        .filter(|ms| *ms >= 6 * H)
        .collect();
    assert_eq!(rebel.len(), 4, "3 вызова до простоя + 1 проба: {rebel:?}");
    assert!(rebel[3] - rebel[2] >= 6 * H, "простой не меньше 6 ч");

    // Сайт с мостом — один вызов за сутки.
    assert_eq!(per_site[BRIDGE].len(), 1);

    let total: usize = per_site.values().map(Vec::len).sum();
    println!(
        "симулятор: {} целей, {subscriptions} подписок, {total} вызовов, мин. зазор {min_gap:?}, \
         среднее опросов на цель {mean:.2}",
        per_target.len()
    );
}
