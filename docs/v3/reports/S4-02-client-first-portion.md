# S4-02 — клиентская часть S4 и серверные модули

Дата: 2026-11-29. Ветка `v3-s4`. План:
[2026-11-29-v3-s4-plan.md](../../superpowers/plans/2026-11-29-v3-s4-plan.md),
спека S4 (D46).

## Сделано

**Ядро (`mangadl-core`)**

- `inventory.rs`: `Inventory` — главы тайтла отрезками по томам, значение
  записи `inventory` (1100 глав подряд ≈ 40 байт); `keys/contains/segments/label`
  для «Где лежит» и чипов; `scan_title` поверх нового `reader::chapter_keys`
  (без подсчёта страниц); `AutoMode` + `decide(mode, title_flag, has_local)
  -> tracker::TrackAction` (тип от S3, временный убран).
- `remote.rs`: `RemoteCommand`, `Select { All | From | Keys }`,
  `CommandStatus`, `next_action` (решение получателя: принять, возобновить,
  отменить, истёк, ошибка) и `select_chapters` (ветка → уникальные → выбор).

**Клиент (`mangadl-tauri`)**

- `device_config.rs` — `device.json` (`install_id`, `tray`,
  `tray_hint_shown`, `update_notified`) в `$MANGADL_HOME/config` или
  `app_config_dir`; единый `setup_app` (у Builder setup один).
- `tray.rs` — значок и меню (Открыть · Проверить новые главы · Выход),
  крестик → трей (первый раз — подсказка тостом), выход с нативным вопросом
  при скачке, автозапуск с `--autostart` (окно стартует скрытым,
  `tauri.windows.conf.json`).
- Один экземпляр — `single-instance` первым плагином. Под `MANGADL_HOME`
  выключен, включает `MANGADL_SINGLE_INSTANCE=1`. Автозапуск под стендом
  пишет значение «MangaDL E2E».
- `notify.rs` — все тосты, клик → окно + `notify://open {route}`,
  диагностика AUMID в лог. `updater.rs` — проверка через 10 с и раз в
  сутки (Rust-таймер, не в debug), установка в один клик, `update://*`.
  Переопределение эндпоинта/pubkey только в devtools.
- `pc_stubs.rs` — те же команды на мобиле. `tauri.conf.json`: без `version`
  (одна версия — workspace), `plugins.updater` с боевым endpoint
  `https://193-181-219-218.sslip.io/v1/update/latest.json`, pubkey пустой до
  ключа админа.

**Сервер (`mangadl-server`)**

- `devices.rs`: `GET /v1/devices` (свои, `current`),
  `DELETE /v1/devices/{id}` (через `auth::revoke_device`, чужое → 404, затем
  `RecordsChanged`). Хук `on_device_revoked`: tombstones
  `inventory/autodl/autodl_rule` устройства и `command_state=cancelled` у
  не принятых им команд (`device=server`, время ≥ хранимого+1). Работает
  для logout, «Выйти на нём» и `admin revoke`.
- `update.rs`: `/v1/update/*` — `ServeDir` из `MANGADL_RELEASES`,
  публичный (без входа и вне 426).

**Релиз и E2E**

- `scripts/release.ps1` + [docs/RELEASE.md](../../RELEASE.md): подпись из
  ENV, `latest.json` + `files/`, сначала установщик, потом манифест;
  порядок с `min-client`.
- `tools/s4/`: `tray.mjs` (стенд), `notify.mjs`, `updater*.mjs`,
  `installed-e2e.ps1` (две подписанные E2E-сборки, временный ключ),
  `serve.mjs`, `wpn-check.mjs`.

## Проверено вживую

- `node tools/e2e/run.mjs tools/s4/scenarios/tray.mjs --port 9224` — **7/7**:
  трей и окно, подсказка значка, крестик → трей (процесс жив), «Открыть»,
  второй запуск завершается и показывает окно первого, автозапуск (своё
  значение в `HKCU\…\Run` с `--autostart`, снятие), трей выкл. → крестик =
  выход. После прогона в `Run` нет значений MangaDL.
- Тост из exe стенда доходит до Windows и находится в `wpndatabase.db` (на
  этом ПК стоит v2 с ярлыком `MangaDL.lnk`, AUMID `dev.mangadl.app`).
  Копия базы читается `node:sqlite`, схема `Notification.HandlerId →
  NotificationHandler.PrimaryId`.

## Гейт

```text
cargo fmt --all --check                                — ok
cargo clippy --workspace --all-targets -- -D warnings  — exit 0
cargo test --workspace                                 — exit 0, 0 упавших
cargo check -p mangadl-tauri --no-default-features     — exit 0
```

Новое: core `inventory` 9 + `remote` 8, tauri lib 9 (device_config 3,
notify 1, updater 1 …), ipc_contract +4, server `tests/devices.rs` 6.

## Решения по ходу

- **Спайк AUMID через реестр не делал.** Нужна отдельная 30-минутная
  сборка с незарегистрированным identifier, а ПК перегружен. Он и не нужен:
  установленные сборки получают AUMID из ярлыка NSIS, а тосты стенд S5
  проверяет на `build.mjs --installer`. В режиме `Unregistered` в лог
  пишется `warn`.
- **`installed-e2e.ps1` (обновление 0.0.1 → 0.0.2 с временным ключом) ещё
  не прогонялся:** две release-сборки — это больше часа под текущей
  нагрузкой. Гоняю следующим шагом, итог будет в S4-03.
- Правки вне зоны (точки встраивания): `reader::chapter_keys`,
  `commands::download_busy`, `lib.rs` → единый `setup_app` (Android-ветка
  S5 с `e2e.env` перенесена туда без изменений), в сервере 2 строки
  `modules()`, `pub mod`, фича `fs` у `tower-http`.
- Ошибка моего слияния (eca5268) потеряла `}` в `ipc_contract.rs`. Нашёл
  гейт, исправлено. На будущее — после слияния гонять тесты крейта, а не
  только `cargo check`.

## IPC для S2 (готово в ветке, точные формы)

| Команда | Аргументы | Ответ |
| --- | --- | --- |
| `tray_get` | — | `bool` |
| `tray_set` | `{ enabled: bool }` | `null` / ошибка-строка |
| `tray_status` | `{ text: string }` («качается: Берсерк 3/12»; `""` — просто MangaDL) | `null` |
| `autostart_get` | — | `bool` |
| `autostart_set` | `{ enabled: bool }` | `null` / ошибка-строка |
| `notify_show` | `{ note: { title, body, route? } }` | `null` |
| `update_status` / `update_check` | — | `{ current, available?, notes?, checked_at?, error?, configured }` |
| `update_install` | — | `null` (процесс уходит под установщик) / ошибка-строка |

События: `tray://check-now` (фронт зовёт `tracker_check_now`),
`notify://open { route }`, `update://available { version }`,
`update://progress { downloaded, total? }`. На Android те же имена —
заглушки («Доступно только на ПК»).

## Дальше

1. `installed-e2e.ps1` → S4-03.
2. После `mangadl-account` (S1-04): IPC на БД аккаунта (`devices_list`,
   `device_revoke`, `inventory_*`, `autodl_*`, `remote_*`), публикация
   инвентаря по триггерам §3.2, `device-sim` по контракту
   `tools/e2e/lib/device-sim.mjs`, тест сходимости.
3. Связка с S3: SSE-толчок синка, записи `tracker` → `decide` → тосты.
