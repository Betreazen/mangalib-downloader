# CLAUDE.md — mangalib-manga-downloader

Гид по проекту для Claude Code и людей. Держи коротким и актуальным.

## Что это

**MangaDL** — мультисорс-загрузчик манги на Rust + Tauri 2 + Svelte 5
(Windows + Android): поиск по многим сайтам сразу, скачивание с того, где
перевод самый актуальный (больше всего уникальных глав). Python-версия
(исходный MangaLib-загрузчик и эталон паритета) удалена — вся разработка
идёт в `mangadl/`.

## v3 — в работе (с 2026-11-29)

Аккаунты через Google и ник, свой сервер Rust/axum + SQLite,
local-first синхронизация прогресса, историй, настроек и логинов сайтов.
Фронт переписывается со Svelte на **React 19 + shadcn/ui + Tailwind v4**
(стиль — эволюция «туши и растра»). Сначала ПК, потом Android.

- Указатель: [docs/v3/README.md](docs/v3/README.md). Решения D1–D43 и
  открытые вопросы — `docs/v3/DISCUSSION.md` (дополнять после каждого
  обсуждения). Спеки — `docs/superpowers/specs/2026-11-29-v3-*`, интерфейс —
  `docs/v3/UI-SPEC.md`, макеты — `docs/v3/mockups/`.
- Статус: спека S1 и макеты одобрены, **код не начат**. Первый шаг — план
  S1 через writing-plans.
- Пока v3 не влит, раздел «Ключевые решения» ниже описывает v2 as-built.
  Отличия v3: состояние уходит из `state.json` в БД аккаунта, у тайтла
  появляется `uid`, экспорт/импорт и `MDLKEYS1` убираются из UI, окно
  входа на сайты попадает в релиз.

## Карта кода

```text
mangadl/
  crates/mangadl-core     ядро (без Tauri):
    source.rs             трейт MangaSource + DTO (god-nodes — менять осознанно)
    registry.rs           реестр 14 источников (id → адаптер, порядок = приоритет)
    aggregator.rs         поиск по всем + группировка + best (макс. уникальных глав)
    sources/*.rs          12 адаптеров (liblib.rs = mangalib/yaoilib/hentailib)
    http.rs               токен-бакет + ретраи (429/5xx/Retry-After)
    bridge.rs             HeadlessBridge (трейт + NoBridge) — mangahub/newmanga
    service.rs            оркестрация скачки глав (раскладка, skip-existing, отчёт)
    library.rs / reader.rs  Library/ на диске: manga.json+state.json+merge+экспорт /
                          скан тайтлов и глав для читалки
    tracker.rs            трекер новых глав tracked-тайтлов + автодокачка (Ф3)
    inventory.rs / remote.rs  v3 S4: главы устройства отрезками + decide /
                          команда «скачать на другом устройстве» (чистая логика)
    top.rs                сводный топ-100: catalog_top 3 сайтов + байес (Ф4)
    download.rs           страницы: fetch_full_bytes, ZIP-главы (comx), терпимость к битым
    convert.rs / package.rs  формат/AVIF→JPG (фича avif) / CBZ
    tokens.rs / storage.rs   tokens.json (~/.mangalib_downloader) / OutputStorage
    devtools.rs / record.rs  per-site прогоны (QA) / запись живых фикстур
  crates/mangadl-sync     v3: Record/Kind, LWW merge, DTO API v1, проекция TitleState, формы IPC S1
  crates/mangadl-server   v3: axum+rusqlite из модулей (modules.rs), вход Google, синк, CLI admin/backup, testkit
  crates/mangadl-account  v3: account.db, outbox, синк-клиент, импорт v2, симулятор сходимости
  crates/mangadl-cli      sources|search|test-source|test-all|record|doctor|sim
  crates/mangadl-tauri    оболочка Tauri 2: commands.rs (IPC), headless_bridge.rs
                          (WebviewBridge), token_capture.rs (окно логина сайтов),
                          S1: account_hub.rs, auth.rs, commands_s1.rs, session_store.rs;
                          S4: tray.rs, notify.rs, updater.rs, device_config.rs
                          (device.json), pc_stubs.rs (заглушки для мобилы)
  ui/                     React 19 + TS + Tailwind v4: src/ipc (api, tauri, fake),
                          src/screens (Главная, Поиск, Тайтл, Читалка, Моё, Топ-100,
                          Онбординг, Настройки, QA), e2e/ (Playwright, compare.mjs)
  tools/e2e/              E2E-стенд .exe (CDP + Playwright, mock-сайт; README)
  tools/s4/               E2E S4: трей, автозапуск, тосты, обновление (README)
  scripts/release.ps1     подписанный релиз + latest.json (docs/RELEASE.md)
docs/                     ARCHITECTURE, SITES, ANDROID-BUILD, AVIF-BUILD,
                          perf-log (журнал оптимизаций)
  v3/                     README, DISCUSSION (решения), UI-SPEC, mockups/
  superpowers/specs/      спеки v3 (обзор, S1)
```

## Как запускать

```bash
cd mangadl
npm --prefix ui run build                   # фронт (после правок ui/ — обязательно)
npm --prefix ui run dev:fake                # фронт на фейковом IPC (без Tauri), :5173
npm --prefix ui test && npm --prefix ui run e2e   # Vitest + Playwright (фейк)
cargo run -p mangadl-tauri                  # GUI
cargo test --workspace                      # PR-гейт (сеть не нужна)
cargo run -p mangadl-cli -- doctor          # health-чек всех сайтов (live)
cargo run -p mangadl-cli -- test-all --verified-only   # pipeline по всем (live)
cargo bench -p mangadl-core --bench hot_paths -- --baseline before  # горячие пути (docs/perf-log.md)
./scripts/android-apk.sh                    # APK в эмулятор (x86_64); aarch64 — телефон
emulator -avd mangadl                       # эмулятор Pixel 6 / Android 14
# QA-окно: $env:MANGADL_MODE="site-test"; cargo run -p mangadl-tauri  (или Ctrl+Shift+D)
# Релиз без QA-панели: cargo tauri build --bundles nsis -- --no-default-features
# Логи: RUST_LOG=mangadl_core=debug (stderr; по умолчанию warn)
```

Перед сдачей: `cargo fmt` → `cargo clippy --workspace --all-targets -- -D warnings`
→ `cargo test --workspace`.

## Ключевые решения

- **Идентичность источника** — `id` в `registry.rs`; агрегатор не знает про
  конкретные модули. Добавить сайт = адаптер `sources/<id>.rs` + запись в
  `entries()` (см. docs/ARCHITECTURE.md «Как добавить источник»).
- **«Актуальнее» = больше уникальных глав** по (том, номер) — не по строкам
  веток. Инвариант закреплён тестом агрегатора.
- **Семейство *Lib** делит один API `api.cdnlibs.org`, различие — `site_id`
  (liblib.rs). Referer + probe живого CDN-сервера обязательны.
- **Headless-мост** — единственный путь для JS/анти-бот шагов (mangahub —
  главы, newmanga — поиск): трейт в ядре, WebviewBridge в Tauri, канал
  результата — `document.title` чанками. В CLI моста нет (`NoBridge` даёт
  внятную ошибку). newmanga не участвует в «поиске по всем» (окно моста во
  время IPC ломает ответ) — только адресно.
- **Паритет платных/скрытых глав**: `Locked`/`Unreleased`/`AuthRequired` в
  `SourceError`; «0 страниц = failed» — общий предохранитель в service.rs.
- **Токены** — dev-удобство: захват из webview (LOGIN_URLS) или ручная
  вставка; newmanga = Basic «логин:пароль». В проде — мастер-аккаунт на сайт.

## Грабли (проверено кровью)

- Правка **только** `ui/` не пересобирает бинарь: `npm --prefix ui run build`,
  затем `touch crates/mangadl-tauri/src/lib.rs` (dist вшивается при компиляции).
- **Фронт вшивается фичей `tauri/custom-protocol`, а не профилем сборки**
  (в крейте `tauri` буквально `dev = !custom-protocol`). Поэтому обычный
  `cargo run -p mangadl-tauri` грузит фронт с vite (`devUrl`) — подними
  `npm --prefix ui run dev`, иначе окно покажет ERR_CONNECTION_REFUSED.
  `cargo tauri build` фичу подставляет сам, прямой `cargo build` — нет.
  И `cargo test` перелинковывает `target/debug/mangadl-tauri.exe` без фичи —
  E2E гоняет копию из `target/e2e/` (`node mangadl/tools/e2e/build.mjs`).
- **Тач-экран ломает то, чего нет на десктопе:** Chromium после каждого тапа
  шлёт синтетический `mousemove` ПЕРЕД `click` (в читалке он зажигал панель,
  а следующий клик её гасил — панель не появлялась вовсе; отсекается
  `e.sourceCapabilities?.firesTouchEvents`); `env(safe-area-inset-*)` в
  Android WebView возвращает нули; `:hover` после тапа залипает. Подробности —
  `ui/src/theme.css` и docs/ANDROID-BUILD.md.
- CSS-селектор по тегу (`nav { position: sticky; top: 12px }`) достаёт до
  новых элементов того же тега: нижняя панель вкладок из-за него растянулась
  на весь экран поверх контента. Правила навигации ограничены `nav.top`.
- JS: `paths.map(convertFileSrc)` ломает URL — map подставляет индекс в
  параметр `protocol`; только `paths.map((p) => convertFileSrc(p))`.
- Настройки из localStorage читаются **синхронно до первой записи**: эффект
  «сохранить» срабатывает при монтировании и затирает сохранённое дефолтами,
  если загрузка асинхронная. В v2 так терялись тема и папка вывода после
  рестарта (поймал E2E-стенд, сценарий v2-regression).
- Android на Windows: пробел в пути ломает NDK-линкер
  (`CARGO_TARGET_DIR=C:/mdlt`), симлинк jniLibs требует Developer Mode —
  обходы в docs/ANDROID-BUILD.md.
- reqwest: фича называется `rustls`, не `rustls-tls`; mangadex требует
  НЕ-браузерный User-Agent.
- Git Bash переписывает аргумент, начинающийся с `/`, в путь Windows
  (`/` → `C:/Program Files/Git/`): `node e2e/shots.mjs / Main` снимал чужой
  адрес. Маршруты скриптам — без ведущего `/` (или `MSYS_NO_PATHCONV=1`).
- Тесты `mangadl-tauri` не должны вызывать код, линкующий API окна
  (`WebviewWindow::close` в Drop и т.п.): тестовому exe без манифеста
  comctl v6 Windows не даёт стартовать (`0xc0000139`) — падают ВСЕ его тесты.
- Обход каталогов — `DirEntry::file_type()`, не `path.is_file()/is_dir()`:
  на Windows это stat на каждый файл (скан библиотеки был 5.8 с вместо 0.5).
- **Тосты Windows молча теряются,** если exe не установлен и лежит не в
  `targetdebug|release` (`targete2e`, свой `CARGO_TARGET_DIR`): плагин
  ставит AUMID = identifier, а ярлыка «Пуск» с ним нет. Проверять тосты
  только на установленной сборке (`tools/s4/installed-e2e.ps1`).
- Под `MANGADL_HOME` (стенд E2E) `single-instance` выключен (стенд запускает
  несколько «устройств»; включает `MANGADL_SINGLE_INSTANCE=1`), а автозапуск
  пишет значение «MangaDL E2E», чтобы не задеть настоящую установку.
- `.cargo/config.toml` форсирует статическую dav1d из `C:\dav1d-install` для
  всех платформ; в CI (Linux) env job переключает на `libdav1d-dev` (dylib).

## Скиллы и правила (что применяем)

- **ponytail** — минимальный работающий код (активен всегда).
- **graphify** — навигация по коду: `graphify query "<вопрос>"`
  (граф в `graphify-out/`).
- **ECC rust-rules** — fmt/clippy -D warnings, thiserror, тесты на фикстурах.
- **spec-pilot** — для крупных новых фич: спека и явное «да» до кода.

## Конвенции

- Комментарии и сообщения — по-русски.
- Один сбойный сайт не должен ронять поиск (агрегатор изолирует ошибки).
- God-nodes (`source.rs`: трейт + DTO) менять только осознанно и с тестами.
- Git: коммитим локально, **не пушим** без явной просьбы. Если параллельно
  работает другая сессия, коммить только свои файлы через pathspec
  (`git commit -- <пути>`).

См. также: `docs/ARCHITECTURE.md`, `docs/SITES.md`, `docs/v3/README.md`.
