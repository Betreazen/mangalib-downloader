# S1-04 — uid тайтла, клиент аккаунта, синк, сходимость, импорт v2

Сессия S1, ветка `v3-s1`, 2026-11-29. Задачи 11–16 плана.

## Что сделано

- **`uid` в `manga.json`** (`mangadl-core/src/library.rs`): UUIDv7 в
  `MangaMeta::new`; единая запись `write_meta` выдаёт uid тайтлу v2 при
  любой записи manga.json; `Library::ensure_uids`, `set_uid`, `dir_by_uid`.
  Папка не переименовывается. Влит `v3` с полем `adult` (S2); в записи
  `title` `adult` берётся из manga.json.
- **`mangadl-account`:** `account.db` (records, outbox, aliases, meta;
  `user_version`), `put_local` (время `max(now, текущее+1)`), `merge_in`
  (LWW), outbox с ack «только если не менялось», алиасы. API для IPC:
  `title_state` / `patch_state` / `remove_bookmark` (tombstone) /
  `put_title`, история (50, tombstones на лишние), настройки (только
  синхронизируемые), логины сайтов (личный, иначе мастер; кэш
  `tokens.json`), `ReportBuffer`.
- **`SyncClient`:** `sync` (outbox пачками по 500, страницы `more`, алиасы,
  поправка часов по `Date` > 2 мин), `flush` (для updater S4),
  `fetch_master`, `send_reports`, `me`, `set_nick`, `logout`,
  `login_google`. HTTP — `mangadl_core::http::client_builder()` (Android TLS);
  десктоп-зависимостей в крейте нет.
- **Симулятор сходимости** `mangadl_account::sim` + `mangadl-cli sim` +
  ручной сценарий [docs/v3/S1-SIM.md](../S1-SIM.md).
- **Импорт v2** `mangadl_account::import_v2`: `scan`, `apply`,
  `apply_export_file` (старый `mangadl-state.json`).

## Тесты

| Набор | Что | Итог |
| --- | --- | --- |
| core `library` | uid выдаётся один раз и переживает перезапись; миграция v2; set_uid | 13 ok |
| account unit | patch/tombstone, история 50 + подъём повтора, настройки, токены (личный > мастер, кэш), буфер отчётов | 5 ok |
| `tests/store.rs` | монотонное время, outbox после перезапуска, ack, LWW, алиасы | 3 ok |
| `tests/sync_client.rs` | обмен через сервер, 426/401 типизированы, flush, офлайн копит outbox, мастер + ник + logout | 5 ok |
| `tests/convergence.rs` | **20 seed × 200 шагов** (правки, офлайн, перестановки) → одинаковые записи; удалённая закладка не возвращается; тайтл с двух сайтов → один uid | 3 ok |
| `tests/import_v2.rs` | сводка, секунды → мс, повторный импорт ничего не меняет, state.json цел; старый файл экспорта | 2 ok |

## Гейт

`cargo fmt --all --check`, `cargo clippy --workspace --all-targets -- -D warnings` и `cargo clippy -p mangadl-tauri --no-default-features --all-targets -- -D warnings`, `cargo test --workspace` (0 упавших), `cargo check -p mangadl-tauri --no-default-features` — все exit 0.

## Решения по ходу

- Перенос по алиасу на клиенте трогает только записи с uid-scope; outbox
  перенесённых — безвредный повтор (сервер свои копии уже перенёс).
- `import_v2`: записи `title` и настройки — с временем 0 (любая правка v3
  новее, повтор — no-op), токены — с mtime `tokens.json`, как в спеке.
- Тайтл старого экспорта без `sources` пропускается (как в v2 `import`).

## Дальше

Tauri (задачи 17–19): loopback-вход, `AccountHub`, IPC S1, синк в фоне —
следующий отчёт S1-05.
