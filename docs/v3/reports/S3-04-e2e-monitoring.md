# S3-04. inkstory вне doctor (D55), E2E трекера, мониторинг сервера

Сессия S3, ветка `v3-s3`, 2026-11-29.

## 1. inkstory (D55)

- `doctor` по умолчанию не опрашивает inkstory: строка
  `skip (мёртв: DNS + Anubis, 2026-11-29)` вместо 5–6 с таймаута
  (`devtools::DOCTOR_SKIP`). Из «поиска по всем» он уже исключён
  (`aggregator::SKIP_IN_AGGREGATE_SEARCH`). Адресно (`test-source`, QA) и в
  реестре остаётся, статус Unverified.
- SITES.md: пометка «DNS + Anubis, 2026-11-29».
- Живая проверка с ПК: `inkstory — skip`, `mangabuff ok (… по «ван пис»)`.

## 2. E2E трекера (спека §8.4) — `tools/e2e/scenarios/tracker.mjs`

Без GUI, против настоящего `mangadl-server` (порт 8788) и mock-сайта стенда
(`MANGADL_E2E_MOCK` у сервера):

1. dev-сессия; устройство пушит `title` (`sources {mock: trk-1}`) и
   `tracked = true` через `/v1/sync`; подписка на `/v1/events` → `hello`.
2. первый опрос → SSE `records` → пулл: запись `tracker` `count 2, new []`.
3. mock выпускает главу 3 → SSE `records` от `server` → пулл: `count 3,
   new ["1-3"]`.
4. `/v1/tracker/status` → `mock: ok`; `admin tracker` → строка `mock ok`.

Прогон: `node tools/e2e/run.mjs tracker --port 9223` — **OK**, 4/4 шага,
≈2 с. Чтобы E2E шёл секундами, у трекера появились ENV
`MANGADL_TRACKER_TICK_MS` и `MANGADL_TRACKER_INTERVAL_MS` (перекрывает
`_INTERVAL_MIN`); в бою не задаются. Клиентская часть (подсказки →
`decide` S4 → уведомление/докачка) встанет в этот сценарий, когда в
приложении будет синк (`mangadl-account`, S1-04).

## 3. Мониторинг — `deploy/status.sh`

С ПК, только чтение: health снаружи, состояние сервиса и рестарты,
`admin tracker` (что сервер реально опрашивает), `admin health` (сбои
клиентов за сутки), число пользователей, WARN/ERROR журнала за 24 ч, диск,
бэкапы и таймер. Снимок добавлен в `docs/v3/STATUS.md` (раздел «Сервер
tidewill»): сервис active, рестартов 0, пользователей 0, **целей трекера 0**
(никто ещё не синкнул tracked-тайтлы), ошибок 0, первый бэкап 30.11 ≈04:15 UTC.

**Нужно решение:** после отзыва временного sudo `status.sh` перестанет
видеть БД и журнал. Предлагаю узкое правило sudoers (только
`/usr/local/bin/mdl-admin admin tracker|health|users` и
`journalctl -u mangadl-server`) — сам не ставлю, это вопрос прав.

## 4. Выкатка сервера с модулями S4 (devices, update) на tidewill

Бинарь — musl из `v3` с S4-02 (гейт v3 на cc65baa зелёный, подтвердил
оркестратор). `deploy/` доработан (14a564e): бэкап БД **прежним** бинарём
до замены (иначе новый прогнал бы миграции devices до снимка), прежний
бинарь → `.prev`, каталог релизов, `MANGADL_RELEASES` в env.

| Время (UTC) | Действие (sudo, `/var/log/mangadl-deploy.log`) |
| --- | --- |
| 21:23:34 | бэкап БД прежним бинарём → `/var/lib/mangadl/backups/mangadl-20261129-212334.db` |
| 21:23:34 | `/opt/mangadl/mangadl-server.prev` ← бинарь от 19:19 (19 244 312 байт); новый — 19 787 848 байт |
| 21:23:34 | env: добавлен `MANGADL_RELEASES=/var/lib/mangadl/releases` |
| 21:23:34 | `/var/lib/mangadl/releases` (mangadl:mangadl 755) + `latest.json` `{"version":"0.0.0"}` |
| 21:23:34 | юниты переустановлены, `mangadl-server` перезапущен; миграции devices применились при старте |
| 21:23:35 | health ok; Caddy «без изменений»; allowlist — 1 адрес (повтор `allow` идемпотентен) |

Проверки снаружи: `/v1/health` → 200, `/v1/update/latest.json` → 200
`{"version":"0.0.0"}` без входа, `/v1/devices` → 401, `/v1/events` → 401,
`/v1/tracker/status` → 401, rustcraft-mc.games → 200. В журнале трекер и
сервер стартовали без ошибок.

**Откат:** `sudo sh ~/mangadl-deploy/rollback.sh --bin` (вернёт `.prev`). Если
прежний бинарь не примет новые таблицы devices (он их просто не знает — не
должен падать), остановить сервис и вернуть БД из бэкапа 21:23:34.

Снимок `deploy/status.sh` перед выкаткой (21:2x UTC): сервис active с
19:19:44, рестартов 0, целей трекера 0, пользователей 0, сбоев 0, WARN/ERROR 0,
диск 29 ГБ свободно, бэкапов не было (первый снят выкаткой), таймер — 04:18 UTC.

## 5. Гейт

На ветке после слияния v3 с S4-02 (53b5b6b, CARGO_BUILD_JOBS=4):

```text
cargo fmt --all --check                                   — ok
cargo clippy --workspace --all-targets -- -D warnings     — ok
cargo test --workspace                                    — ok: 314 passed, 0 failed (30 бинарей)
cargo check -p mangadl-tauri --no-default-features        — ok
```

E2E `node tools/e2e/run.mjs tracker --port 9223` — OK 4/4.

## Дальше

Клиентская часть S3 после S1-04: `mangadl-account/src/events.rs` (приёмник
SSE), `tracker_hints.rs`, `covered` по `/v1/tracker/status` для клиентского
таймера; затем E2E с GUI (S4 — уведомления).
