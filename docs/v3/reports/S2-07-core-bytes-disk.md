# S2-07 — `ReaderChapter.bytes` и `disk_free`

Коммит **9e7b651** в `v3-s2` трогает только `mangadl/crates/` и
`mangadl/Cargo.lock`. Его можно влить в `v3` отдельно.

- **`ReaderChapter.bytes: u64`** (`reader.rs`) — сумма размеров страниц
  главы. Считается в том же проходе, что и число страниц (`image_stats`,
  `DirEntry::metadata`: на Windows размер приходит с обходом каталога,
  отдельного stat нет). Только для `library_title` (`count_pages = true`),
  сканер библиотеки отдаёт 0 и не замедляется. Фронт оценивает «~M МБ»
  перед скачкой.
- **IPC `disk_free(path) → u64`** (`commands.rs`, точка встраивания в
  `mangadl-tauri` с пометкой): свободное место на диске папки, для
  «Свободно N ГБ» в онбординге и настройках. Если папки ещё нет, берётся
  ближайший существующий предок. Windows — `GetDiskFreeSpaceExW` из
  `windows-sys` 0.61, unix (в т.ч. Android) — `rustix::fs::statvfs`. Оба
  крейта уже были в дереве зависимостей, новых в сборке нет. Зарегистрирована
  в обоих списках `generate_handler!` (с `devtools` и без).
- **Тесты:** `reader::chapter_list_parses_sorts_and_skips_empty` проверяет
  `bytes`; `ipc_contract::disk_free_reports_space_even_for_missing_folder`
  проверяет существующую папку и несуществующую вложенную.

## Гейт (`CARGO_BUILD_JOBS=4`)

`cargo fmt --check` ✓ · `clippy --workspace --all-targets -D warnings` ✓ ·
`cargo test -p mangadl-core` ✓ (0 FAILED, юнит-тестов ядра 132) ·
`cargo test -p mangadl-tauri --test ipc_contract` ✓ (19, с `disk_free`) ·
`cargo check -p mangadl-tauri --no-default-features` ✓.
