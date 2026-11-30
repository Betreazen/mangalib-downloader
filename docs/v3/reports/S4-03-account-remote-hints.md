# S4-03 — обновления вживую, IPC на БД аккаунта, device-sim, подсказки трекера

Дата: 2026-11-30. Ветка `v3-s4`. Спека S4 (D46), план B из
[плана S4](../../superpowers/plans/2026-11-29-v3-s4-plan.md).

## Проверено вживую

- **Установленная сборка** (`tools/e2e/installed-e2e.ps1`, две подписанные
  E2E-версии, временный ключ): тост дошёл до Windows (`dev.mangadl.app.e2e`);
  битая подпись отвергнута, приложение живо; **обновление 0.0.1 → 0.0.2 в
  один клик**, `ProductVersion` установленного exe = 0.0.2. Ярлыков,
  записей удаления и процессов после прогона не осталось.
- **Боевой сервер:** `https://193-181-219-218.sslip.io/v1/update/latest.json`
  → 200 без входа (тестовый манифест S3). Endpoint в `tauri.conf.json` уже
  указывает туда; не хватает только pubkey админа.
- **Сквозной S4 без GUI** (`node tools/e2e/remote-sim.mjs`: сервер на 8789 +
  два `device-sim` одного пользователя) — все шаги зелёные: ПК публикует
  инвентарь → телефон видит «гл. 1–2»; телефон шлёт команду → ПК в `serve`
  принимает и «качает» → у телефона `done` (2 гл.) и новые главы ПК в
  инвентаре; `admin revoke` ПК → его главы пропадают у телефона (хук
  отзыва).
- Сценарий трея на стенде — 7/7 (после перехода сценариев на `lib/proc.mjs`).
- **На настоящем .exe** (`node tools/e2e/run.mjs s4-remote --port 9224`: приложение = «ПК», device-sim = «телефон», сервер 8789) — 7/7: вход восстановлен, `library_list` → инвентарь у телефона, команда телефона → `remote_commands_pending`, `remote_command_report(done)` → done у телефона, `devices_list`/`autodl_*`, `device_revoke` → сессия телефона 401. `tray` на том же exe — 7/7.
- `installed-e2e` после фикса пароля упирается в проверку версий `tauri` 2.12.7 против `@tauri-apps/api` 2.11.1 (пин S2 во фронте) — повтор после слияния React-фронта.

## Сделано

**Логика над БД аккаунта** — `mangadl-account/src/devices.rs` (новый файл
S4 в крейте S1, нужен и Tauri, и device-sim):
`publish` (диск → `inventory`, tombstones пропавших тайтлов, запись только
при изменении), `inventory_map/of`, `rule`/`title_flag`, `process` (принять /
возобновить / отменить / истёк / ошибка), `pending`, `sent`,
`finished_unseen` (тост отправителю один раз, отметка в локальной meta),
`plan_hint` (подсказка трекера → Skip / Notify{missing} / Download{dir}).

**Tauri** — `devices.rs` (IPC + разбор команд после каждого `sync://done`),
`autodl.rs` (`tracker://hints` → `plan_hint` → докачка только с сайта
подсказки через `check_title{only}` или тост без похода на сайт; клиентский
таймер раз в `trackerHours` по tracked-тайтлам, сайты из
`TrackerStatus::covered()` пропускаются; итог — один тост и
`tracker://auto`). Инвентарь публикуется из `library_list` и после
`download_chapters`. Updater перед установкой зовёт `hub().flush()`.

**device-sim** (`tools/device-sim`, бинарь `target/debug/device-sim.exe`) —
по контракту `tools/e2e/lib/device-sim.mjs`: `login-dev` (через
`mangadl-server admin dev-session`, env `MANGADL_DB`), `push-inventory`,
`send <device> <uid> all|from:N|keys:a,b`, `status`,
`serve [--exec fake|real] [--interval N] [--fail-rate x]` (JSON по строке:
`ready`, `sync`, `command {id,state,done}`, `sent_done`). `--library` —
папка вывода, тайтлы в её `Library/`.

## IPC для S2 (новое в этой порции)

| Команда | Аргументы | Ответ |
| --- | --- | --- |
| `devices_list` | — | `[{id, name, platform, app_version, created_at, last_seen, current, this_device, chapters}]` (без сети — кэш) |
| `device_revoke` | `{id}` | `null` («Выйти на нём», своё — `auth_logout`) |
| `inventory_all` | — | `{uid: [{device_id, this_device, count, label}]}` |
| `inventory_title` | `{uid}` | `[{device_id, this_device, count, label, segments: [[from,to]], keys: [..]}]` |
| `autodl_rule_get` / `autodl_rule_set` | — / `{mode: "all"\|"selected"\|"notify"}` | режим / `null` |
| `autodl_title_get` / `autodl_title_set` | `{uid}` / `{uid, on: bool\|null}` | `bool\|null` / `null` (`null` = по умолчанию) |
| `remote_download` | `{target, job: {uid, title, cover_url?, source_id, manga_id, branch_id?, select: {kind:"all"}\|{kind:"from",chapter}\|{kind:"keys",keys}}}` | id команды |
| `remote_commands_sent` | `{uid?}` | `[{id, command, status: {state, done?, failed?, locked?, error?, at}\|null}]` |
| `remote_command_cancel` | `{id}` | `null` |
| `remote_commands_pending` | — | `[{id, command}]` — звать при монтировании очереди |
| `remote_command_report` | `{id, report: {state: "done"\|"failed"\|"cancelled", done?, failed?, locked?, error?}}` | `null` |

События: `remote://command {id, command}` (поставить в очередь с подписью
«с <устройства>»), `remote://cancel {id}` (убрать, если не начато, и
`remote_command_report(cancelled)`), `remote://state` (моя команда
закончена), `tracker://auto [{uid, title, action: "download"|"notify", count}]`.
Без входа — `not_signed_in`.

## Гейт

После `git merge v3` (S3-05, S5-04), CARGO_BUILD_JOBS=4:

```text
cargo fmt --all --check                                — ok
cargo clippy --workspace --all-targets -- -D warnings  — exit 0
cargo test --workspace                                 — exit 0, 40 бинарей ok, 0 упавших
cargo check -p mangadl-tauri --no-default-features     — exit 0
```

Новое: account `devices` 6 (publish, process ×2, sender, правила,
plan_hint), tauri `autodl` 2, server `devices` 6 (в т.ч. хук отзыва).
Android-clippy (`device_name` под `cfg(desktop)`, замечание S5) — отдельным
коммитом.

## Формы событий S4 (полностью)

| Событие | Полезная нагрузка | Когда |
| --- | --- | --- |
| `remote://command` | `{id, command: RemoteCommand}` | после синка: новая или возобновлённая команда для этого устройства (раз за запуск) |
| `remote://cancel` | `{id}` | отправитель отменил принятую команду |
| `remote://state` | `{id, command, status: CommandStatus}` | моя команда закончена у получателя (один раз) |
| `tracker://auto` | `[{uid, title, action: "download"|"notify", count}]` | итог пачки подсказок трекера / прохода клиентского таймера |
| `tray://check-now` | `null` | пункт трея «Проверить новые главы» |
| `notify://open` | `{route: "title:<uid>"|"about"|null}` | клик по уведомлению |
| `update://available` | `{version}` | нашлась новая версия |
| `update://progress` | `{downloaded, total?}` | загрузка обновления |

`RemoteCommand = {target, from, uid, title, cover_url, source_id, manga_id,
branch_id?, select, created_at}`; `CommandStatus = {state, done?, failed?,
locked?, error?, at}`. Отдельного `inventory://changed` нет: инвентарь
приходит синком, экраны перечитывают `inventory_all`/`inventory_title` по
`sync://done` (S1).

## Решения по ходу

- **Логика S4 над аккаунтом — в `mangadl-account/devices.rs`**, а не в
  Tauri: device-sim (и Android S5) зовут те же функции. Встраивание в зону
  S1: `pub mod devices` в `lib.rs`, `SyncClient::devices/revoke_device`,
  `DeviceRow` переехал в `mangadl-sync` (сервер реэкспортирует),
  `Library::titles` стал `pub`.
- **`install_id` убран из `device.json`:** у S1 свой (`<config>/install_id`),
  два id — путаница.
- **Тосты по подсказкам — одним пакетом на синк**; тайтл без папки на
  устройстве → только уведомление (качать некуда).
- **Свой «ПК» в «Где лежит» — из записи**, а не с диска (спека §3.2):
  публикация идёт при каждом `library_list`, разница незаметна, кода меньше.
- Локальный трекер v2 (`tracker_check_now` от Svelte) пока жив рядом с
  Rust-таймером; S2 при склейке может его не звать.

## Для S5

`lib/device-sim.mjs`: второй `close()` на Windows висит — у убитого
процесса `exitCode` остаётся `null` (заполняется `signalCode`), а
`exit` уже был. Нужна проверка `serveProc.exitCode === null &&
serveProc.signalCode === null`. В `remote-sim.mjs` обойдено флагом.

## Дальше

- E2E на `.exe` для IPC S4 (команда от device-sim → `remote_commands_pending`
  у приложения) — после следующей сборки стенда.
- Хвосты S4 по спеке закрыты, кроме приёмки на двух ПК (D37) и ключа
  подписи админа.
