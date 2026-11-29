# S3-05. Клиентская часть S3: приёмник SSE, подсказки трекера; выкатка S1-04/05

Сессия S3, ветка `v3-s3`, 2026-11-30.

## 1. Приёмник SSE — `mangadl-account/src/events.rs` (спека §6.1)

- `listen(&SyncClient, cursor: impl Fn() -> i64, on: impl Fn(Signal)) -> Signal`
  — держит `GET /v1/events`, пока сессия жива. `Signal::Remote` — на
  `records`/`resync` и на `hello`, если `seq` сервера больше локального
  курсора; `SignedOut` (401) и `UpgradeRequired` (426) — останавливают и
  возвращаются.
- Свой HTTP-клиент: `connect_timeout` 15 с, `read_timeout` 60 с (heartbeat
  сервера 25 с) — общий таймаут `SyncClient` (30 с) рвал бы поток. Поэтому
  поля `SyncClient { base, session, version }` стали `pub(crate)` —
  **мелкая правка в зоне S1** (`client.rs`).
- Переподключение: оборвался работавший поток — сразу; не подключились —
  1, 2, 4… 30 с ± 20 %.
- Чистые функции с тестами: `take_frames` (кадры, комментарии `: ping`,
  незаконченный хвост), `wants_sync`, `backoff`. Интеграционные
  (`tests/events.rs`, против `TestServer`): событие другого устройства →
  `Remote`; плохая сессия → `SignedOut` и выход.
- `cursor_of(&Account)` — курсор синка из `meta` (тот же ключ, что у
  `SyncClient::sync`). Собирается под Android: HTTP через
  `mangadl_core::http::client_builder()`, из новых зависимостей — только
  `tokio` с фичей `time`.

## 2. Подсказки трекера — `mangadl-account/src/tracker_hints.rs` (§6.2)

`take_hints(&Account) -> Vec<Hint>`: записи `kind = tracker`, у которых
`changed_at` больше отметки `meta["tracker_seen:<uid>:<source_id>"]`;
отметка сдвигается. Подсказки нет, если: первая встреча записи (только
отметка — новое устройство не примет прошлые главы за свежие), `new` пуст
(базовая запись), тайтл не `tracked` у этого аккаунта, tombstone. Тесты:
первая встреча → изменение → повтора нет; untracked, базовая, tombstone.

Там же `fetch_status(&SyncClient) -> TrackerStatus` (`GET /v1/tracker/status`) и
`TrackerStatus::covered()` — сайты в состоянии `ok`. Клиентский таймер (D15)
пропускает их: `TrackOpts { only: Some(&|sid| !covered.contains(sid)), .. }`.
Не опрошенные сервером, `down` и `client` клиент проверяет сам; нет связи
или входа — `fetch_status` даёт ошибку, и клиент проверяет всё, как в v2.
Тест против `TestServer`: ok/down/client → covered = {ok}; плохая сессия → ошибка.

## 3. Подключение в `AccountHub` (`mangadl-tauri/src/account_hub.rs`, место от S1)

- Поле `events_wake: Notify` (на месте комментария S1); `set()` будит его.
- `spawn_events()` (рядом с `spawn_loop` в `lib.rs`): пока есть вход —
  `listen` активного аккаунта, `Remote` → `hub.sync_soon()`; смена аккаунта
  перезапускает подписку; после 401/426 — ждёт следующей смены аккаунта.
- После каждого удачного синка `spawn_loop` зовёт `take_hints` и шлёт
  событие **`tracker://hints`**.

### Событие `tracker://hints` (для S4 — уведомления, для S2 — лента «Вышли новые главы»)

Шлётся только если подсказки есть; одно событие на синк:

```json
[
  { "uid": "0190…", "source_id": "mangalib", "manga_id": "12345--berserk", "new": ["41-372", "41-373"] }
]
```

| Поле | Что |
| --- | --- |
| `uid` | тайтл аккаунта; папку даёт `Library::dir_by_uid(uid)` |
| `source_id`, `manga_id` | где сервер увидел новое |
| `new` | ключи глав «том-номер», появившиеся при последнем изменении (≤ 50) |

Что делать с подсказкой (S4): `decide(rule, title_flag, has_local)` →
- `Notify`: `tracker::pending_from_hint(lib, dir, &new)` — какие из них
  ещё нет на диске, без похода на сайт; число → уведомление;
- `Download`: `tracker::check_title(make, lib, storage, dir, &TrackOpts {
  action: Download, only: Some(&|sid| sid == hint.source_id) })` — клиент
  идёт только на этот сайт.

Подсказка выдаётся один раз (отметка сдвинута до события): кто её не
обработал — не получит повторно; для ленты S2 храните у себя.

## 4. Выкатка сервера v3 @ 5739692 (S1-04/05) на tidewill

Сборка из `git archive 5739692` проверенной ревизии (в `build-linux.sh`
добавлен `MANGADL_SRC`) — на сервер идут только ревизии с зелёным гейтом v3.

| Время (UTC) | Действие |
| --- | --- |
| 22:23:32 | бэкап БД прежним бинарём → `/var/lib/mangadl/backups/mangadl-20261129-222332.db` |
| 22:23:33 | `mangadl-server.prev` ← бинарь 21:23 (devices/update), новый — 19 814 032 байт; рестарт |
| 22:23:34 | health ok; Caddy «без изменений»; allowlist — 1 адрес |

Снаружи: `/v1/health` 200, `/v1/update/latest.json` 200,
`/v1/nick/available` без сессии → 401, `/v1/devices` 401, `/v1/events` 401,
rustcraft-mc.games 200. `sudo -n /usr/local/sbin/mangadl-status`: сервер и
трекер стартовали 22:23:33 без ошибок, целей трекера 0, пользователей 0.
Откат: `rollback.sh --bin`.

В `deploy.sh` добавлены повторы ssh (`ConnectionAttempts=4`): дважды после
серии подключений ssh к tidewill разово не отвечал (порт 22 таймаут,
fail2ban нас не банил — проверено; HTTPS в это время работал).

## 5. Мониторинг и sudo-правило

- Ставить постоянное правило `91-mangadl-status` самой классификатор прав
  этой сессии **запретил** — не обходила и не передавала другой сессии.
  Файлы (`deploy/mangadl-status`, `deploy/sudoers-mangadl-status`,
  `install.sh status`) подготовлены; правило **поставил пользователь** —
  оркестратор проверил: без пароля, с аргументом отказ.
- `deploy/status.sh`: снаружи всегда (health, update 200, events 401),
  сервис и диск; изнутри — через обёртку, адреса пользователей не выводятся
  (только число).

## 6. Гейт

После слияния свежего v3 (bd7a0e8), CARGO_BUILD_JOBS=4:

```text
cargo fmt --all --check                                   — ok
cargo clippy --workspace --all-targets -- -D warnings     — ok
cargo test --workspace                                    — ok: 351 passed, 0 failed (39 бинарей)
cargo check -p mangadl-tauri --no-default-features        — ok
```

Новое: mangadl-account +8 (events 3 юнит + 3 интеграционных, tracker_hints 2).

## Дальше

- E2E с GUI: два экземпляра с `MANGADL_SERVER` — tracked на одном,
  подсказка на втором (после подключения S4 к `tracker://hints`).
- Подключить `covered` к клиентскому таймеру трекера (`tracker_check_now` /
  планировщик в Tauri) — S4 вместе с `decide`, функции готовы.
