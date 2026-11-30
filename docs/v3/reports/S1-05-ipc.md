# S1-05 — вход на ПК, IPC S1, синк в фоне

Сессия S1, ветка `v3-s1`, 2026-11-29. Задачи 17–19 плана.

## Для S2: команды и события

Формы закреплены в `mangadl_sync::ipc` и `tests/ipc_contract.rs`
(`s1_shapes_match_frontend`, `s1_commands_are_registered`). Аргументы — как
из JS (camelCase). Ошибка любой команды — строка.

| Команда | Аргументы | Ответ |
| --- | --- | --- |
| `auth_status` | — | `{signed_in, user: {id, nick}\|null, nick, server, last_sync: мс\|null, pending, email: string\|null}` |
| `auth_login` | — | `null`; итог — событие `auth://done {ok, error, needs_nick}` |
| `auth_cancel` | — | `null`; ждущий вход завершится `auth://done {ok:false, error:"вход отменён"}` |
| `auth_logout` | `{force}` | `null`; без сети и с неотправленным — ошибка `unsynced:<N>` |
| `set_nick` | `{nick}` | сохранённый ник; ошибка — текст («этот ник уже занят», правила) |
| `nick_check` | `{nick}` | `{available, error}`: проверка на лету; `error` — правила, «этот ник уже занят» или `offline` (сервер: `GET /v1/nick/available?nick=` → `{available, reason}`) |
| `sync_now` | — | `null`; итог — `sync://done {pulled, pushed, error}` |
| `set_output_root` | `{outputRoot}` | `null`: звать на старте и при смене папки (переписывание uid по склейке) |
| `import_v2_scan` | `{outputRoot, settings}` | `{titles, read, bookmarks, logins, settings, tracked, sites: [source_id], path, last_used_ms: мс\|null}` |
| `import_v2_apply` | `{outputRoot, settings}` | то же |
| `import_v2_file` | `{outputRoot}` | то же или `null` (диалог отменён) |
| `history_push` | `{kind: "search"\|"recent", key, value}` | `null` |
| `history_list` | `{kind}` | `[{key, value, updated_at}]`, новые сначала, ≤ 50 |
| `history_remove` | `{kind, key}` | `null` — «×» у записи (tombstone) |
| `history_clear` | `{kind}` | число удалённых — «Очистить» |
| `token_sources` | — | `[{source_id, origin: "personal"\|"master"\|"none"}]` по всем сайтам реестра (экран входов, D43) |
| `settings_get` | — | `{theme?, makeCbz?, skipExisting?, trackerHours?, adult?, reports?}` |
| `settings_patch` | `{patch}` | итоговый объект; прочие ключи игнорируются |

- Коды ошибок: `not_signed_in` (команды S1 без входа), `unsynced:<N>`,
  в `sync://done.error` — `offline`, `signed_out` (сессия отозвана: вход
  заново), `upgrade_required` (426), иначе текст сервера.
- `sync://done` приходит после каждого прохода синка: старт, правка + 2 с,
  фокус окна, `sync_now`, раз в 2 мин; при ошибке — пауза 5 с … 5 мин.
- `auth://nick` (payload — строка ника) приходит, когда синк узнал о смене
  ника на другом устройстве; `auth_status.nick` к этому моменту уже новый.
- `state_get`/`state_patch`/`remove_bookmark`, `list_tokens`/`save_token`/
  `clear_token` — **прежние формы**. С входом они работают с аккаунтом
  (время правки ставит аккаунт, время из патча игнорируется; удаление
  закладки — tombstone); без входа — как в v2 (`state.json`, `tokens.json`).
- `settings` в `import_v2_*` — объект настроек v2 из localStorage
  (`mangadl.settings.v2`), из него берутся только синхронизируемые ключи.
- `tokens_export_blob`/`tokens_import_blob`/`state_export`/`state_import`
  (D21) пока зарегистрированы: их зовёт старый Svelte-UI. Удалить вместе с
  ним — задача S2 при склейке (одна строка в `lib.rs::handler!`).
- Окно входа на сайты (`login_sources`/`open_login`) теперь в релизе
  (D34), пойманный токен ложится в аккаунт.

## Для S4 и S5

- `account_hub::hub().flush().await` — последний синк перед установкой
  обновления (≤ 15 с, без сети — `Ok(false)`).
- Сессия — только через `session_store::{save, load, clear}`: Windows →
  Credential Manager; под `MANGADL_HOME` — файл `<accounts>/<user>/session`;
  Android — заглушка с ошибкой (место для Keystore-плагина S5).
- `install_id` — `<config>/install_id`, уходит в `/v1/auth/google`.
- Место для приёмника SSE (S3) — помечено в `AccountHub`.
- ENV клиента: **`MANGADL_SERVER`** (адрес сервера; по умолчанию
  `http://127.0.0.1:8787`), `MANGADL_HOME`, `MANGADL_GOOGLE_CLIENT_ID`/`_SECRET`
  (runtime или при сборке).
- Сценарий стенда: `tools/e2e/scenarios/s1-sync.mjs` (два `.exe` +
  локальный сервер, вход через dev-session).

## Проверки

`cargo fmt --all --check`, `cargo clippy --workspace --all-targets -- -D warnings` и `cargo clippy -p mangadl-tauri --no-default-features --all-targets -- -D warnings`, `cargo test --workspace` (0 упавших), `cargo check -p mangadl-tauri --no-default-features` — все exit 0.

## Живая проверка

Стенд E2E: `tools/e2e/scenarios/s1-sync.mjs` (два `.exe` + локальный сервер, вход через dev-session). Первый прогон нашёл баг: после склейки перенесённые записи ждали в outbox до двухминутного таймера. Исправлено в `SyncClient::sync` (лишний проход, если пришли алиасы) и закреплено тестом сходимости. Повторный прогон на исправленном `.exe` — **OK, 9/9 шагов**: сервер, две dev-сессии, вход восстановлен из сессии, импорт v2 + прогресс + настройка + история → синк (0,5 с), склейка тайтла из разных папок в один uid и чужой прогресс на B (0,5 с), настройки и история из аккаунта, удалённая закладка не возвращается, после выхода `not_signed_in`, папка аккаунта удалена, `Library/` цела.

Живой вход Google на сервере tidewill (`https://193-181-219-218.sslip.io`, `/v1/health` отвечает) — приёмка пользователем: `scripts/s1-acceptance.ps1` + раздел «Приёмка на tidewill» в [S1-SIM.md](../S1-SIM.md). Браузерный вход за пользователя не выполнялся.

## Решения по ходу

- Без входа state- и token-команды работают по v2, а не отвечают
  `not_signed_in`: так старый Svelte-UI и smoke-сценарии стенда не
  ломаются до React. Онбординг S2 всё равно не пускает дальше без входа (D5).
- `AccountHub` глобальный (`hub()`): команды ядра берут токены через
  `account_hub::tokens()` без `State` в сигнатурах.
- Локальный трекер v2 (`tracker_check_now`) по-прежнему читает `tracked`
  из `state.json`; с входом флаг живёт в аккаунте. Серверный трекер — S3
  (D15/D33), поэтому отдельно это не чиню.
- Список регистрации команд в `lib.rs` один (макрос `handler!`), раньше было
  две копии для сборок с devtools и без.

## Нужно от пользователя (финальная приёмка)

Шаг «кликнуть в браузере» при живом входе Google — сценарий в
[docs/v3/S1-SIM.md](../S1-SIM.md), раздел «Живой вход через Google».
