# S1-02 — `mangadl-sync` и каркас `mangadl-server`

Сессия S1, ветка `v3-s1`, 2026-11-29. Задачи 1–3 плана.

## Что сделано

- **`mangadl-sync`** — `Record`, `Kind` (16 видов: 10 из спеки, 5 для S4 и
  `tracker` для S3), `merge` (LWW: время, потом device; у `title` `sources`
  объединяются), `clamp_future`, DTO API v1 (`DeviceInfo.install_id`,
  `GoogleAuthRequest.nonce`), `valid_nick`, `version_lt`, проекция
  `TitleState` ↔ записи (`title.rs`), формы IPC S1 (`ipc.rs`).
- **`mangadl-server`, каркас:** модули, именованные миграции, `AuthUser`
  (скользящая сессия), version-gate (426), публичные маршруты, хук отзыва
  устройства, `Event`, `testkit`, `GET /v1/health` и `GET /v1/me`. CLI:
  `serve`, `admin allow|deny|dev-session|gen-key`.
- **Контракт-тест IPC S1** в `mangadl-tauri/tests/ipc_contract.rs`
  (`s1_shapes_match_frontend`): формы для фейка S2 закреплены.
- Раздел «Сервер v3 (mangadl-server) — as-built, каркас» в docs/ARCHITECTURE.md.

## Как встроить модуль (S3, S4)

```rust
// mangadl-server/src/devices.rs
pub const MODULE: Module = Module {
    name: "devices",
    migrations: &[Migration { name: "001_devices", sql: "CREATE TABLE …;" }],
    routes,                                 // fn() -> Router<AppState>, полные пути /v1/…
    on_device_revoked: Some(on_revoked),    // fn(&Transaction, &RevokeCtx) -> Result<(), ApiError>
    ..Module::EMPTY
};
// + строка в src/modules.rs::modules():  crate::devices::MODULE,
```

- `routes` идут под 426 и лимитами, `public_routes` без них (`/v1/update/*`).
  `start: Some(fn(AppState))` — фоновая задача (трекер).
- Обработчик: `async fn h(State(st): State<AppState>, u: AuthUser) -> Result<Json<T>, ApiError>`;
  БД — `st.db.call(move |conn| …).await`; время — `st.now_ms()`.
- События: `st.events` (`broadcast::Sender<Event>`), `Event::RecordsChanged { user_id, seq, device_id }`.
- Отзыв: `auth::revoke_device(tx, &st.revoke_hooks, &RevokeCtx { cipher, user_id, device_id, now_ms })`.
- Тест: `TestServer::start_with_modules(|m| m.push(MODULE)).await`,
  `srv.session(email, device)`, `srv.client(&s.token).get("/v1/…")`,
  `srv.set_now(ms)`, `mint_id_token(&claims)`. Пример — `tests/skeleton.rs`.
- Миграции: `_migrations(module, name)`. Применённый шаг не править, только добавлять новый.

## Запросы S3 (D53): что уже есть, что будет

| # | Что | Где |
| --- | --- | --- |
| 14 | `Kind::Tracker` (scope = uid, `is_server_only()`); клиентский push `tracker` отбрасывается | `Kind` — уже в этом коммите; отбрасывание — в задаче 6 (`sync::store::apply_sync`) |
| 15 | `sync::store::write_as_server(&AppState, user_id, Vec<Record>) -> Result<Option<i64>, ApiError>`: LWW, seq, uid по алиасу, `device = "server"`, событие `RecordsChanged { device_id: "server" }` | задача 6, идёт следующей |
| 16 | `st.cipher` (`TokenCipher::decrypt`), чтение личного токена — `sync::store::get(tx, &st.cipher, user, Kind::SiteToken, "", source)`; мастер — `tokens::master_token(tx, cipher, source) -> Option<String>` | задачи 6 и 8 |
| 17 | `admin tracker`: S3 добавляет вариант `Tracker { #[command(subcommand)] cmd: … }` в `AdminCmd` (`src/main.rs`) и строку в `match`; место для приёмника SSE в `AccountHub` | задачи 10 и 18 |

## Гейт

```text
cargo fmt --all --check                                   — ok
cargo clippy --workspace --all-targets -- -D warnings     — ok
cargo test --workspace                                    — ok
cargo check -p mangadl-tauri --no-default-features        — ok
```

Все четыре шага — exit 0. `cargo test --workspace`: 0 упавших; новое — mangadl-sync 14, mangadl-server 2 юнит + 10 интеграционных (tests/skeleton.rs), ipc_contract +1 (`s1_shapes_match_frontend`).

## Дальше

Задача 6 (синк + `write_as_server`) — сразу после этого коммита, затем 4–5, 7–10.
Перед задачей 11 — `git merge v3` (поле `adult` от S2 уже там).

## Решения, принятые по ходу

- `reqwest` у сервера — обычная зависимость: JWKS Google нужен и без testkit.
- `jsonwebtoken` 10 — с фичами `rust_crypto` и `use_pem`.
- Каркас содержит `admin dev-session|allow|deny|gen-key` уже сейчас, а не в
  задаче 10: они нужны стенду S5 и симуляторам S3/S4.
