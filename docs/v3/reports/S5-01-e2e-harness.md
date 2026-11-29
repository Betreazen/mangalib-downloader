# S5-01 — E2E-стенд для .exe и симулятор пользователя

Сессия S5, ветка `v3-s5`, 2026-11-29.

## Итог

Стенд `mangadl/tools/e2e/` готов. Смоук «запуск → поиск → тайтл → скачка
→ библиотека → читалка» проходит на текущем Svelte-UI против mock-сайта
примерно за 2 с. Два экземпляра параллельно (порты 9225 и 9226) тоже
проходят. Настоящие данные пользователя не тронуты: в `~/.mangalib_downloader`,
`%APPDATA%/dev.mangadl.app` и `%LOCALAPPDATA%/dev.mangadl.app/EBWebView`
файлы не менялись с июля.

## Что сделано

**Стенд (зона S5):**

- `build.mjs` — сборка exe для стенда: `ui/dist`, `touch lib.rs`,
  `cargo build --features tauri/custom-protocol`, копия в `target/e2e/`.
  **Грабли, найденные по ходу:** гейт `cargo test` перелинковывает
  `target/debug/mangadl-tauri.exe` без фичи, и E2E молча получает exe,
  который грузит vite. Поэтому стенд гоняет копию из `target/e2e/`, а на
  exe без вшитого фронта падает с внятной ошибкой.
- `run.mjs` — раннер `node run.mjs <сценарий> [--port] [--bin] [--live] [--keep] [--out]`.
- `lib/app.mjs` — запуск exe с изоляцией и CDP, `connectOverCDP`, поиск
  главного окна, хелперы `invoke` / `waitText` / `click` / `fill` /
  `screenshot`, сбор консоли и `pageerror`.
- `lib/journal.mjs` — шаги симулятора, скриншот после каждого шага,
  `report.md` и `journal.json`.
- `lib/mock-server.mjs` — mock-сайт на `node:http`. Свой каталог, PNG без
  зависимостей, статусы 402/425 для «платной» и «не вышла», журнал `hits`.
- `scenarios/smoke.mjs`, `README.md` (как подключать свои сценарии).
- Зависимость одна: `playwright-core` (браузер не качается).

**Выбор пути: WebView2 + CDP + Playwright, а не tauri-driver.** CDP-путь
задокументирован Microsoft для WebView2 и не требует отдельного драйвера.
tauri-driver нужен `msedgedriver` строго под версию WebView2, а такая связка
ломается при каждом обновлении Edge. Консоль, сеть и `evaluate` через CDP
доступны из коробки.

## Правки вне зоны S5 (свести с S1)

Все правки мелкие. Без заданных env поведение прежнее.

| Файл | Правка |
| --- | --- |
| `mangadl-core/src/tokens.rs` | `home_override()` — env `MANGADL_HOME`. `config_dir()` при нём даёт `<home>/config` (приоритет выше `set_config_dir`) |
| `mangadl-core/src/sources/mock.rs` (новый), `sources/mod.rs`, `registry.rs` | mock-источник. При env `MANGADL_E2E_MOCK=<url>` реестр состоит только из него. Тест на wiremock |
| `mangadl-tauri/src/commands.rs` | `top_cache_path` и `default_output_dir_data` учитывают `MANGADL_HOME` |
| `mangadl-tauri/src/lib.rs` | файл-лог `mangadl.log` пишется в `MANGADL_HOME`, если тот задан (иначе параллельные экземпляры затирают общий `%TEMP%/mangadl.log`) |
| `docs/ARCHITECTURE.md` | пункт 6 в «Тестирование и QA» |

**Просьба к S1 и S4:** новые папки (БД аккаунта, инвентарь и т.п.) берите
из `tokens::home_override()`, когда он задан. Так стенд останется
изолированным. Если S1 перенесёт `home_override` в более подходящий модуль,
я не против: стенду нужен только сам env `MANGADL_HOME`.

## Гейты

```text
cargo fmt                                              — чисто
cargo clippy --workspace --all-targets -- -D warnings  — Finished, 0 warnings
cargo test --workspace                                 — все test result: ok, 0 failed
cargo check -p mangadl-tauri --no-default-features     — Finished
node tools/e2e/build.mjs && node tools/e2e/run.mjs smoke — 7/7 ✔, OK (после гейтов)
две параллельные копии smoke (9225 и 9226)              — обе OK
```

## Задел (не сделано, место есть)

- Локальный `mangadl-server` и «второе устройство»: `launch({ device: 2 })`
  даёт порт + 1000 и свою папку, `launch({ env })` передаёт адрес сервера.
  Имя env задаст S1.
- Живой режим `--live` есть, но живого сценария нет: сайты нестабильны,
  для гейта он не годится.
- Сборка exe — отдельный шаг (`build.mjs`), в раннер не встроена:
  пересобирать при каждом прогоне дорого, а `--bin` позволяет гонять любой
  exe (в том числе релизный).

## Что дальше

Спека S5 (Android: вход Google на Android, React-UI на мобильном, SAF,
foreground-service, стенд для эмулятора) — на одобрение пользователю.

## Вопросы пользователю

Нет.
