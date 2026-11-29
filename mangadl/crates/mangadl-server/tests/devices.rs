//! S4: /v1/devices (список, «Выйти на нём») и раздача обновлений /v1/update/*.
use mangadl_server::devices::DeviceRow;
use mangadl_server::testkit::{TestClient, TestServer};
use mangadl_sync::{Kind, Record, SyncResponse};
use serde_json::json;

#[tokio::test]
async fn lists_only_own_devices_and_marks_current() {
    let srv = TestServer::start().await;
    let pc = srv.session("a@x.io", "ПК");
    let phone = srv.session("a@x.io", "Телефон");
    let _other = srv.session("b@x.io", "Чужой ноутбук");

    let r = srv.client(&pc.token).get("/v1/devices").await;
    assert_eq!(r.status(), 200);
    let rows: Vec<DeviceRow> = r.json().await.unwrap();
    let mut names: Vec<&str> = rows.iter().map(|d| d.name.as_str()).collect();
    names.sort();
    assert_eq!(names, ["ПК", "Телефон"]);
    let current: Vec<&str> = rows
        .iter()
        .filter(|d| d.current)
        .map(|d| d.id.as_str())
        .collect();
    assert_eq!(current, [pc.device_id.as_str()]);
    assert!(rows.iter().any(|d| d.id == phone.device_id));
}

#[tokio::test]
async fn revoke_other_device_kills_its_session_only() {
    let srv = TestServer::start().await;
    let pc = srv.session("a@x.io", "ПК");
    let phone = srv.session("a@x.io", "Телефон");

    let r = srv
        .client(&pc.token)
        .delete(&format!("/v1/devices/{}", phone.device_id))
        .await;
    assert_eq!(r.status(), 204);
    assert_eq!(srv.client(&phone.token).get("/v1/me").await.status(), 401);
    assert_eq!(srv.client(&pc.token).get("/v1/me").await.status(), 200);
}

#[tokio::test]
async fn foreign_or_unknown_device_is_404() {
    let srv = TestServer::start().await;
    let a = srv.session("a@x.io", "ПК");
    let b = srv.session("b@x.io", "Ноутбук");
    for id in [b.device_id.as_str(), "нет-такого"] {
        let r = srv
            .client(&a.token)
            .delete(&format!("/v1/devices/{id}"))
            .await;
        assert_eq!(r.status(), 404, "{id}");
    }
    assert_eq!(srv.client(&b.token).get("/v1/me").await.status(), 200);
}

#[tokio::test]
async fn devices_need_session() {
    let srv = TestServer::start().await;
    assert_eq!(srv.client("bad").get("/v1/devices").await.status(), 401);
}

/// Единственный тест, который трогает ENV `MANGADL_RELEASES`: каталог задаётся
/// до старта сервера, другие тесты этого файла его не читают.
#[tokio::test]
async fn update_is_public_outside_426_and_stays_in_dir() {
    let tmp = tempfile::tempdir().unwrap();
    let dir = tmp.path().join("releases");
    std::fs::create_dir_all(dir.join("files")).unwrap();
    std::fs::write(dir.join("latest.json"), r#"{"version":"0.3.0"}"#).unwrap();
    std::fs::write(dir.join("files/MangaDL_0.3.0_x64-setup.exe"), b"MZ").unwrap();
    std::fs::write(tmp.path().join("secret.txt"), b"x").unwrap(); // рядом, вне каталога
    std::env::set_var(mangadl_server::update::RELEASES_ENV, &dir);

    // Клиент ниже минимума и без сессии всё равно получает обновление.
    let srv = TestServer::start_with(|c| c.min_client = "9.0.0".into()).await;
    let http = reqwest::Client::new();
    let get = |p: &str| http.get(format!("{}{p}", srv.base)).send();

    let r = get("/v1/update/latest.json").await.unwrap();
    assert_eq!(r.status(), 200);
    assert_eq!(r.text().await.unwrap(), r#"{"version":"0.3.0"}"#);
    let r = get("/v1/update/files/MangaDL_0.3.0_x64-setup.exe")
        .await
        .unwrap();
    assert_eq!(r.bytes().await.unwrap().as_ref(), b"MZ");

    // Обычные маршруты по-прежнему под 426.
    let s = srv.session("a@x.io", "ПК");
    assert_eq!(
        srv.client(&s.token)
            .version("0.1.0")
            .get("/v1/devices")
            .await
            .status(),
        426
    );

    // Выход за каталог (закодированные `..`) — не 200.
    for p in [
        "/v1/update/..%2Fsecret.txt",
        "/v1/update/files/..%2F..%2Fsecret.txt",
    ] {
        assert_ne!(get(p).await.unwrap().status(), 200, "{p}");
    }
}

fn rec(kind: Kind, scope: &str, key: &str, value: serde_json::Value, dev: &str) -> Record {
    Record {
        kind,
        scope: scope.into(),
        key: key.into(),
        value: Some(value),
        updated_at: 1_000,
        device: dev.into(),
    }
}

async fn sync(c: &TestClient, cursor: i64, push: Vec<Record>) -> SyncResponse {
    let r = c
        .post("/v1/sync", &json!({"cursor": cursor, "push": push}))
        .await;
    assert_eq!(r.status(), 200);
    r.json().await.unwrap()
}

#[tokio::test]
async fn revoke_tombstones_device_records_and_cancels_its_pending_commands() {
    let srv = TestServer::start().await;
    let pc = srv.session("a@x.io", "ПК");
    let phone = srv.session("a@x.io", "Телефон");
    let (cpc, cphone) = (srv.client(&pc.token), srv.client(&phone.token));
    let ph = phone.device_id.as_str();
    let cmd = |target: &str| {
        json!({"target": target, "from": "x", "uid": "u1", "title": "T",
        "source_id": "mangalib", "manga_id": "1", "select": {"kind": "all"}, "created_at": 1})
    };

    // Телефон публикует свои главы и правило; ПК шлёт команды телефону и себе,
    // одну из команд телефон уже принял.
    sync(
        &cphone,
        0,
        vec![
            rec(
                Kind::Inventory,
                "u1",
                ph,
                json!({"count": 1, "vols": {}}),
                ph,
            ),
            rec(Kind::AutodlRule, "", ph, json!({"mode": "notify"}), ph),
            rec(
                Kind::CommandState,
                "",
                "c-accepted",
                json!({"state": "accepted", "at": 1}),
                ph,
            ),
        ],
    )
    .await;
    let cur = sync(
        &cpc,
        0,
        vec![
            rec(
                Kind::Inventory,
                "u1",
                &pc.device_id,
                json!({"count": 2, "vols": {}}),
                &pc.device_id,
            ),
            rec(Kind::Command, "", "c-phone", cmd(ph), &pc.device_id),
            rec(Kind::Command, "", "c-accepted", cmd(ph), &pc.device_id),
            rec(Kind::Command, "", "c-pc", cmd(&pc.device_id), &pc.device_id),
        ],
    )
    .await
    .cursor;

    let r = cpc.delete(&format!("/v1/devices/{ph}")).await;
    assert_eq!(r.status(), 204);

    let pull = sync(&cpc, cur, vec![]).await.pull;
    let got: Vec<(Kind, &str, &str, Option<&str>)> = pull
        .iter()
        .map(|r| {
            (
                r.kind,
                r.scope.as_str(),
                r.key.as_str(),
                r.value
                    .as_ref()
                    .map(|v| v["state"].as_str().unwrap_or("value")),
            )
        })
        .collect();
    assert!(got.contains(&(Kind::Inventory, "u1", ph, None)), "{got:?}");
    assert!(got.contains(&(Kind::AutodlRule, "", ph, None)), "{got:?}");
    assert!(
        got.contains(&(Kind::CommandState, "", "c-phone", Some("cancelled"))),
        "{got:?}"
    );
    // Принятая телефоном и адресованная ПК команды не тронуты, инвентарь ПК тоже.
    assert_eq!(got.len(), 3, "{got:?}");
    assert!(pull.iter().all(|r| r.device == "server"));
}
