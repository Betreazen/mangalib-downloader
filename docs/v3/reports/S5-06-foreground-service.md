# S5-06 — скачка в фоне на Android (foreground-service)

Сессия S5, ветка `v3-s5`, 2026-11-30. Спека S5 § 7, этап A.

## Итог

Пока идёт скачка, Android не убьёт свёрнутое приложение: работает
foreground-service с уведомлением о прогрессе, по окончании приходит итог.
Сценарий приёмки § 10.3 п. 3 автоматизирован и проходит на эмуляторе:
`download-bg` — 40 глав, приложение сразу свёрнуто (HOME), сервис на
переднем плане, итог «Скачано глав: 40» в уведомлении, все 40 глав на
диске — **✔**.

## Что сделано

**Плагин** (`tauri-plugin-mangadl-mobile`):
- `DownloadService` (Kotlin): тип `dataSync`, `START_NOT_STICKY`, канал
  «Скачивание» (низкая важность, без звука), постоянное уведомление
  «Тайтл · гл. N / M · стр. P / Q» с полосой и итоговое по стопу; тап
  открывает приложение. Манифест плагина сливается в манифест приложения
  (`FOREGROUND_SERVICE`, `…_DATA_SYNC`, `POST_NOTIFICATIONS`, `WAKE_LOCK`).
- Rust-API: `download_service_start / update / stop`,
  `request_notification_permission` (встроенная команда Tauri по алиасу
  `notifications`). Проба стенда `download_service_probe`.
- androidx.core поднят до 1.13.1 (`ServiceCompat.startForeground` — с 1.12).

**Встраивание** (минимально, как просил оркестратор):
`mangadl-tauri/src/mobile_service.rs` (только Android) — сервис на время
вызова `download_chapters` (очередь на фронте, по джобу за раз), прогресс —
из того же колбэка, что шлёт `download://progress` (формы событий не
менялись), Drop-guard останавливает при любом выходе. Разрешение на
уведомления спрашивается один раз в фоне и не задерживает скачку; без него
сервис работает, уведомление скрыто. Точка в `commands.rs` — 3 строки под
`cfg(target_os = "android")`, модуль объявлен в `lib.rs` — **точки
встраивания в зону S1, отмечаю**.

**Попутно:** `LOGIN_USER_AGENT` в `lib.rs` под `#[cfg(desktop)]` — оба
потребителя десктопные, на Android константа была мёртвой и валила
`clippy -D warnings` под Android-целью.

**Стенд:** сценарий `download-bg`; в mock-каталоге тайтл на 40 глав
(«Длинный тайтл E2E», не пересекается с запросом смоука); `--android`
выдаёт `POST_NOTIFICATIONS` после `pm clear` — иначе системный диалог на
первой скачке перекрывал клики смоука (сценарий, проверяющий сам диалог,
делает `pm revoke`). Шаг сервиса в `plugin` проверяет оба уведомления
строго (с опросом до 5 с).

## Проверено на новом lib.rs (AccountHub, mangadl-account)

APK собирается, на эмуляторе: `smoke` 5/5 (дважды), `plugin` 7/7,
`download-bg` ✔.

## Гейты

```text
cargo fmt --all --check                                   — exit 0
cargo clippy --workspace --all-targets -- -D warnings     — exit 0
cargo clippy -p mangadl-tauri --lib --target x86_64-linux-android -- -D warnings — exit 0
cargo test --workspace                                    — exit 0, 44 × test result: ok, 0 FAILED
cargo check -p mangadl-tauri --no-default-features        — exit 0
npm --prefix tools/e2e test                               — 2/2
```

## Дальше

S5-07: общая папка через «Доступ ко всем файлам» (§ 8) — Kotlin-часть
написана (`storageStatus`, `storageRequestAllFiles`, `MANAGE_EXTERNAL_STORAGE`),
дальше Rust и выбор папки на Android (`pick_output_dir` → общая
`/storage/emulated/0/MangaDL`, если разрешено), сценарий `storage`.
