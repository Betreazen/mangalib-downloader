# S5-05 — сценарии S4 в общем стенде

Сессия S5, ветка `v3-s5`, 2026-11-30. Просьба оркестратора после S4-02.

## Итог

`tools/s4` перенесён в `tools/e2e`, проверка тостов одна, закрытие exe
учитывает трей. На свежем exe (v3 с S4-02 + плагин S5) все ПК-сценарии
стенда зелёные, `tray` (S4) — **7/7 ✔** уже из общего стенда.

## Что перенесено и как

| Было (`tools/s4`) | Стало (`tools/e2e`) |
| --- | --- |
| `scenarios/tray.mjs`, `updater.mjs`, `updater-badsig.mjs` | `scenarios/` без изменений, запуск по имени: `run.mjs tray --port 9224` |
| `scenarios/notify.mjs` + `wpn-check.mjs` | `scenarios/notify.mjs` на `lib/toasts.mjs` (`waitToast` с фильтром по времени); `wpn-check.mjs` удалён |
| `serve.mjs` | `lib/serve-releases.mjs` |
| `e2e.conf.json` | слит с моим: `identifier dev.mangadl.app.e2e`, «MangaDL E2E», `bundle.targets nsis`, `updater.dangerousInsecureTransportProtocol` |
| `installed-e2e.ps1` | `tools/e2e/installed-e2e.ps1` — отдельным скриптом (две release-сборки, долго), пути поправлены, `CARGO_BUILD_JOBS=4` |
| `README.md` | разделы в README стенда («Готовые сценарии», «Трей и закрытие») |

**Почему тосты — `toasts.mjs`, а не `wpn-check.mjs`:** база
уведомлений открывается напрямую на чтение (проверено, копия не нужна), а
фильтр `since` отсекает старые тосты с тем же текстом. `wpn-check.mjs`
копировал базу и искал по всей истории обработчика.

Ссылки на `tools/s4` обновлены в CLAUDE.md, ARCHITECTURE.md, RELEASE.md
(планы и отчёты S4 — история, не трогал).

## Стенд и трей

- **Крестик уводит в трей** — мягкое закрытие (WM_CLOSE) больше не завершает
  процесс. `App.close()` на ПК сначала выключает трей (`tray_set
  {enabled:false}`), потом закрывает окно, через 5 с — жёстко. Прогоны не
  тормозят (смоук целиком 9 с).
- **`app.proc` вернул** (сценарии S4 смотрят `exitCode`, `spawnfile`) — я
  убирал его при рефакторинге под Android.
- **Single-instance** под `MANGADL_HOME` выключен (S4), несколько
  «устройств» стенда запускаются параллельно; `tray` включает его через
  `MANGADL_SINGLE_INSTANCE=1`.

## Слияние v3 (S4-02)

Конфликты в `lib.rs` (S4 перестроил `run()`), `Cargo.toml` (члены
workspace) и `Cargo.lock`. Разрешил: плагин регистрируется в общей цепочке
`.plugin(dialog).plugin(mangadl_mobile).setup(setup_app)`, члены — оба
(`mangadl-account` + плагин), lock — из v3 + минимальное обновление cargo.
Чтение `e2e.env` в Android-ветке `setup_app` сохранилось.

## Попутно

- `mangadl-account` (S1) собирается под `aarch64-linux-android`: шаг CI
  `android-core` для него теперь активен и проходит локально.
- `build.mjs --installer` удаляет свою временную папку с конфигом.
- Мои временные папки от прошлых прогонов удалены. Папки
  `mangadl-e2e-srv-*`, `-s1-*`, `-9224-*` от прогонов S1/S4 не трогал
  (стенд оставляет их при провале для разбора — их владельцы могут удалить).

## Гейты

```text
cargo fmt --all --check                                   — exit 0
cargo clippy --workspace --all-targets -- -D warnings     — exit 0
cargo test --workspace                                    — exit 0, 38 × test result: ok, 0 FAILED
cargo check -p mangadl-tauri --no-default-features        — exit 0
cargo check -p mangadl-account --target aarch64-linux-android — exit 0
npm --prefix tools/e2e test                               — 2/2
smoke / v2-regression / server-smoke / plugin (ПК)        — OK / OK / OK / OK
tray --port 9224 (S4)                                     — 7/7 ✔
```

## Дальше

- Плагин: foreground-service скачки (§ 7) — Kotlin-часть уже пишется,
  затем Rust-API и встраивание в очередь скачки (точка в `commands.rs`).
- Затем «Доступ ко всем файлам» (§ 8).
