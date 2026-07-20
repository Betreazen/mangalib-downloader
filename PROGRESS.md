# PROGRESS.md — журнал работ

Живой лог: что сделано, что дальше. Свежее — сверху.

## 2026-07-20 — Фаза 7 (продолжение): Android-тулчейн с нуля + debug-APK СОБРАН

По просьбе «собери весь тулчейн на пк для создания APK» — поставил всё с нуля и
собрал APK (машина была чистая: ни Java, ни SDK, ни таргетов).

**Тулчейн:** Temurin JDK 17 (winget) → Android cmdline-tools (zip →
`cmdline-tools/latest/`) → `sdkmanager` platform-tools + platforms;android-34 +
build-tools;34 + **NDK 26.3.11579264** → rust-таргеты (4 ABI) → `cargo tauri
android init` (создал `gen/android`, закоммичен; бинари игнорируются вложенными
.gitignore). Иконки: `cargo tauri icon` (нужен `icons/source.png` — сгенерил).

**Правки кода под Android (компилируются и на desktop, 94 теста зелёные):**
- `commands.rs`: `pick_output_dir`/`default_output_dir` cfg-разделены —
  `blocking_pick_folder` не существует на мобиле; на Android отдаём app-data-dir
  (`app_output_dir`, `FsStorage` пишет туда без SAF). Импорт `DialogExt` —
  `#[cfg(desktop)]`.
- Иконки: `bundle.icon` → полный набор PNG (иначе `generate_context!` падал на
  `icons/icon.png`).

**Две грабли Windows (описаны в docs/ANDROID-BUILD.md):**
1. **Пробел в пути** `C:\Claude code projects\...` ломает NDK-обёртку
   `clang.cmd` (batch спотыкается о `code` → link exit 255). Решение:
   `CARGO_TARGET_DIR=C:/mdlt` (линкер работает только с `target/`). После этого
   `.so` слинковался — **aws-lc-sys/ring кросс-скомпилировались под NDK**.
2. **Симлинк** `.so`→`jniLibs` требует Developer Mode (нет админ-прав). Обход:
   `cargo build` `.so` → ручная копия в `jniLibs/arm64-v8a/` → `gradlew
   assembleArm64Debug -x rustBuildArm64Debug` (минуя симлинк-шаг tauri-cli).
   Gradle-дистрибутив качал вручную (curl) — wrapper ловил таймаут.

**Итог:** `app-arm64-debug.apk` (282 МБ debug, arm64-v8a, фронт вшит в `.so`),
скопирован в `~/Downloads/MangaDL-arm64-debug.apk`. Ставится `adb install`.
**Установка на устройство + live-смоук (поиск→скачка, DoD-8) — за пользователем**
(устройство/эмулятор не подключены). Release-стрип (~20 МБ) + подпись keystore —
по инструкции.

Git-политика прежняя: коммит локально, **не пушим**.

## 2026-07-20 — Фаза 7: сборка Windows + Android-задел + паритет-гейт (Win СДЕЛАНО; Android/live — за пользователем)

Пользователь дал «да» на Фазу 7 с оговоркой: Android-тулчейна на машине нет (нет
SDK/NDK/Java/rust-таргетов) — **Windows + гейт закрываем сейчас, Android — код-задел**.

**Windows-сборка (DoD-6 — ЗАКРЫТ):**
- Поставлен `tauri-cli v2.11.4`. Собран релизный `--no-default-features`
  (без QA-панели, как решено на Фазе 5): `target/release/mangadl-tauri.exe`
  (23.8 МБ, фронт `ui/dist` вшит). Смоук-запуск — окно живёт (закрыт принудительно).
- `bundle.active=true`, `targets:["nsis"]` (NSIS без WiX). Собран установщик
  `target/release/bundle/nsis/MangaDL_0.1.0_x64-setup.exe` (5.3 МБ) — «ставится
  на чистой машине без Python». Грабля: `cargo tauri build --bundles nsis --
  --no-default-features` (флаги cargo после `--`); `beforeBuildCommand` ловит
  чужой CWD при бандле — фронт собираем заранее `npm --prefix ui run build`.

**Android код-задел (компилируется на desktop, APK НЕ собран — нет тулчейна):**
- `[lib] crate-type = ["staticlib","cdylib","rlib"]` — `cargo tauri android`
  грузит крейт как cdylib. Lib переименована в `mangadl_tauri_lib` (Tauri-
  конвенция: иначе lib и bin `mangadl-tauri` делят имя вывода → warning);
  обновлены `main.rs` и `tests/ipc_contract.rs`.
- `#[cfg_attr(mobile, tauri::mobile_entry_point)]` на `run()` — точка входа
  Android/iOS (на desktop — no-op).
- Решение по хранилищу (ponytail): на Android v1 пишем в **app external files
  dir** — обычный путь ФС, `FsStorage` работает без изменений (ARCHITECTURE §11.1
  «app-dir»). Произвольная SAF-папка и foreground-service — follow-up (описаны).
- **`docs/ANDROID-BUILD.md`** — воспроизводимый рецепт: тулчейн (JDK/SDK/NDK/
  таргеты), `cargo tauri android init/build`, подпись APK, план SAF/сервиса.

**Паритет-гейт (`spec/migration-tauri-rust/PARITY-STATUS.md` — новый):**
- Офлайн-часть **зелёная**: `cargo fmt --check` ✓, `clippy -D warnings` ✓,
  `cargo test --workspace` — **94 теста ✓** (после переименования lib +
  mobile_entry_point + crate-type; `--no-default-features` тоже собирается).
- Закрыто: DoD-1 (5/5 тайтлов), ретраи/429, нормализация/best, грязные данные,
  AVIF-решение, раскладка DoD-3, **DoD-6 (Windows)**.
- **За пользователем/устройством:** живая скачка с токеном (п.4/п.9 — нужен
  аккаунт), **DoD-8 (APK)** — сборка по `ANDROID-BUILD.md` на машине с Android SDK.
- Известные не-регрессы (inkstory обфускация CDN, mangalib 403, mangahub→JS) —
  совпадают с Python-эталоном, вынесены в бэклог, гейт не блокируют.

**Архивация Python (D4):** в корневой `README.md` добавлена архивная пометка —
Python/PySide6 остаётся **рабочим эталоном паритета**, НЕ удаляется до закрытия
всего чеклиста живьём (п.4/п.9/п.11). Мультисорс-ядро Python тоже рабочее.

Git-политика прежняя: коммит локально, **не пушим**. Следующее (за пользователем):
Android APK по `docs/ANDROID-BUILD.md` + живые прогоны токена/скачки.

## 2026-07-20 — Фаза 6: захват токенов из вебвью (СДЕЛАНО; AC-6 — за живым логином)

Порт `token_window.py` на Tauri. **Решение D3: один путь — webview + чтение
хранилища через JS-eval** (перехват HTTP-заголовков намеренно НЕ делаем; тот же
путь работает на desktop и Android). Путь A из TZ §Фаза6 сознательно опущен как
лишняя платформенная сложность — следуем D3 (ARCHITECTURE §7 / PRD / README).

**Tauri (`mangadl-tauri`) — новый `token_capture.rs` (за фичей `devtools`):**
- `LOGIN_URLS` — порт 1:1 (10 источников: *Lib-семья, remanga, senkuro,
  inkstory, mangahub, mangadex).
- `open_login(source_id)` — открывает (или переиспользует по метке `login`)
  вебвью-окно страницы логина; в него инъектируется `CAPTURE_SCRIPT`.
- `CAPTURE_SCRIPT` — источник-агностичный JS-опросчик: каждые 1.5 с сканирует
  `localStorage`/`sessionStorage`/cookie на `eyJ…`-JWT (порт `_show_storage`),
  при находке зовёт `token_found` через `window.__TAURI__.core.invoke`.
- `token_found(token)` — принадлежность источнику берём из `CURRENT_SOURCE`
  (окно переиспользуется, скрипт источник не знает), сохраняем в `tokens.json`
  (`tokens::save_token`, тот же файл/формат, что у Python; `Bearer `-префикс —
  `normalize_token` в liblib его нормализует), эмитим `token://captured` в UI.
- `login_sources()` — id для кнопок фронта.
- Команды в devtools-ветке `generate_handler!`; релиз `--no-default-features`
  без модуля/окна логина (проверено — компилируется).

**Capability `capabilities/login.json`:** окно `login` получает IPC из вебвью
через `remote.urls`, **ограниченный доменами `LOGIN_URLS`** (apex + `*.` каждого
из 10 сайтов) — не `https://*` (дисциплина по security-правилу). Без неё
инъектированный скрипт не смог бы позвать команду с удалённой страницы.
`tauri.conf.json`: `withGlobalTauri: true` (чтобы скрипт видел
`window.__TAURI__.core.invoke`).

**Svelte-фронт (`Settings.svelte`):** в dev-сборке блок токенов получил кнопки
«🔓 войти: <id>» по `login_sources`; `open_login` открывает окно логина;
слушатель `token://captured` обновляет список сохранённых токенов и показывает
«🔑 пойман». Ручная вставка Bearer осталась запасным путём. Текст «появится в
Фазе 6» убран.

**Тесты:** IPC-контракт `login_urls_reference_known_sources` — каждый
login-источник есть в реестре, URL — https, `login_sources()` совпадает по длине
с `LOGIN_URLS`. Итого workspace: **94 зелёных** (было 93).

**Проверено:** fmt/clippy/`cargo test --workspace` зелёные; `ui` собирается;
`--no-default-features` собирается; capability `login.json` провалидирована на
`generate_context!` (компиляция); smoke-запуск окна в `site-test` — живёт
(закрыт принудительно, SIGTERM). **AC-6 (живой Bearer после логина на *Lib и
отдача 18+/лицензии) требует ручного входа в аккаунт — за пользователем.**

Git-политика прежняя: коммит локально, **не пушим**. Дальше — Фаза 7 (сборка
Win+Android, SAF-хранилище/foreground-service, полный паритет-гейт).

## 2026-07-20 — Фаза 4: основной UI Tauri + IPC (СДЕЛАНО; AC-4 закрыт, клик-тур за пользователем)

**Ядро (`mangadl-core`):**
- `service.rs` — оркестрация скачки глав (порт service.py на мультисорс-путь):
  раскладка Python 1:1 (DoD-3) `<тайтл>/<источник>/<глава>/original|converted/`
  + CBZ `<глава> [original|converted].cbz`; skip-existing (докачка), отчёт
  (done/locked/unreleased/failed/skipped), прогресс-колбэк формы ProgressFn,
  отмена между главами; ошибка главы не прерывает остальные. Пишет только через
  `OutputStorage` (Android-реализация встанет без правок). `unique_chapters` —
  дедуп по (том, номер), первая ветка (как в мультисорс-CLI).
- `download.rs`: `DownloadOpts.convert_quality` — конвертация каждой страницы в
  `converted/NNN.jpg` при скачке (порт `_save_page`: сбой конвертации → рядом
  кладётся оригинал); spawn_blocking, дефолт None — старое поведение.
- `aggregator.rs`: AggregatedTitle/SourceMatch теперь Deserialize (фронт
  возвращает тайтл в `enrich_title`).

**Tauri (`mangadl-tauri`) — `commands.rs`, все команды ARCHITECTURE §8:**
- `search_all` (сортировка групп по числу сайтов, как CLI), `enrich_title`,
  `get_chapters`, `download_chapters` (события `download://progress`,
  payload формы ProgressFn из service.py) + `cancel_download` (AtomicBool,
  одна активная скачка), `list_tokens` (только id, сами токены фронту не
  отдаются)/`save_token`/`clear_token`, `default_output_dir`
  (<Загрузки>/MangaDL), `pick_output_dir` — нативный пикер
  (tauri-plugin-dialog). Регистрация одним generate_handler в обеих
  конфигурациях (с devtools и `--no-default-features` — проверено, собирается).

**Svelte-фронт (ARCHITECTURE §9):**
- **Поиск** — карточки сгруппированных тайтлов («⭐ лучший: N гл.», разворот по
  сайтам, обложки, ошибки источников свёрнуты), «Открыть» = enrich_counts.
- **Тайтл** — мастер-деталь (источники слева, главы справа; <700px — одна
  колонка), switcher источника, фильтр ветки перевода («авто» = уникальные
  главы, первая ветка), выбор глав чекбоксами/диапазоном, виртуализация
  списка (свой VirtualList, без зависимостей).
- **Загрузки** — прогресс-бары главы/страницы по событиям, отмена, итоговый
  отчёт (скачано/пропущено/платные/не вышло/ошибки), путь к папке.
- **Настройки** — папка (пикер + правка), CBZ/convert/skip-existing
  (localStorage), токены: список сохранённых + ручная вставка Bearer
  (окно захвата — Фаза 6). QA-панель и хоткей Ctrl+Shift+D — как были.

**Тесты:** ядро — `service_download.rs` (wiremock + фейковый источник):
раскладка DoD-3 с конвертацией PNG→JPEG и обоими CBZ, skip-existing при
повторе, отмена, convert=off; IPC-контракт (TESTING §6) — roundtrip
AggregatedTitle/ChapterInfo, формы SearchResponse/ProgressEvent/
DownloadReport/JobOpts-дефолты. Итого workspace: **93 зелёных** (было 82).

**Проверено:** fmt/clippy/`cargo test --workspace` зелёные; `ui` собирается;
`--no-default-features` собирается; smoke-запуск окна — живёт (закрыто
принудительно). Ручной клик-тур (поиск→тайтл→скачка→файлы на диске, DoD-3
вживую) — за пользователем; узкий брейкпоинт проверить ресайзом окна.

Git-политика прежняя: коммит локально, **не пушим**. Дальше — Фаза 6 (захват
токенов из вебвью) или Фаза 7 (сборка Win+Android, паритет-гейт).

## 2026-07-20 — Фаза 5: dev-инструменты тестирования (СДЕЛАНО; AC-5 закрыт)

Сделана раньше Фазы 4 по явной просьбе; для QA-панели поднят минимальный
Tauri+Svelte-каркас (он же станет основой Фазы 4 — основной UI туда доложится).

**Ядро (`mangadl-core`):**
- `record.rs` — запись сырых ответов API: адаптеры «капают» тела в глобальный
  приёмник (tap в `get_text` всех 7 адаптеров), команда складывает их в
  `fixtures/<source>/recorded/NN-<slug>.<ext>` (существующие golden не трогает).
- `devtools.rs` расширен: `TestOpts` (stop_after=search|chapters|pages|download —
  точечные шаги TESTING §1), `first_page_preview_b64` (PNG-миниатюра ≤240px,
  b64 — видно, что скачалась картинка), `run_doctor` перенесён из CLI в ядро
  (общий для CLI и GUI-вкладки), `record_site` (прогон + запись фикстур).
- Новая зависимость: `base64` (превью).

**CLI (`mangadl-cli`), TESTING §3:**
- `test-all [query] [--verified-only]` — pipeline по всем: stub→skip,
  unverified→warn, exit≠0 только по verified; сводка с пометками шагов
  (search✓ chapters✓ …). Запрос по умолчанию «берсерк».
- `record <id> <query>` — фикстуры с живого API + отчёт.
- Live-смоук `tests/live_smoke.rs`: полный pipeline всех verified — только при
  `MANGADL_LIVE=1` (env-вариант гейта из TESTING §3), иначе skip.

**Tauri-оболочка (`mangadl-tauri`) + Svelte-фронт (`mangadl/ui`):**
- Tauri 2 (окно 1100×780, bundle выключен, иконка-заглушка icons/icon.ico);
  фронт: Vite + Svelte 5, сборка `ui/dist` вшивается в бинарь
  (`npm --prefix ui run build` перед cargo build).
- IPC: `app_bootstrap` (режим, наличие devtools, реестр источников) +
  за фичей `devtools`: `dev_run_site_test(source_id, query, use_token, opts)`,
  `dev_record`, `dev_doctor`. Релиз без панели: `--no-default-features`
  (проверено, компилируется). Грабля: pub-команда в корне lib.rs ловит E0255
  (дубль macro_export) — команды приватные, логика в pub-функциях.
- QA-панель (TESTING §1): switcher источника, запрос, «с токеном», Run full
  pipeline / Search only / Chapters only / Pages only, тайминги шагов, счётчики,
  URL страниц, превью первой страницы, ветки, «Save as fixture»; вкладка
  «Здоровье источников» (doctor). Включение: `MANGADL_MODE=site-test` /
  `--mode site-test` / хоткей Ctrl+Shift+D (в сборке с devtools).
- IPC-контракт тесты (TESTING §6): 5 тестов формы JSON (SiteTestReport,
  TestOpts, DoctorRow, Bootstrap, RecordResponse) — фронт и ядро не разъедутся.

**CI:** PR-гейт собирает и тестирует весь workspace (добавлены webkit2gtk-деп-ы
Linux + node/npm-сборка ui). Новый `nightly.yml`: матрица test-source по
10 сайтам (свой запрос на сайт) + doctor, по cron 03:00 UTC и вручную;
падение сайта — сигнал, не блок PR.

**Проверено:** fmt/clippy/`cargo test --workspace` зелёные (82 теста);
`record senkuro берсерк` → 3 файла в fixtures/senkuro/recorded/ (удалены после
проверки); окно в `MANGADL_MODE=site-test` поднимается и живёт (smoke, закрыто
принудительно); `test-all --verified-only` вживую: remanga/senkuro/inkstory —
полный pipeline ✓, shikimori/ranobelib ✓ (свои ограничения), FAIL'ы — ровно
известные с Фазы 3 (mangalib CDN 403 на Berserk Memorial → Фаза 7; mangahub
главы в JS → бэклог; yaoilib/animelib — запроса нет в каталоге; hentailib —
18+ без токена). Ручной клик-тур по панели за пользователем.

Git-политика прежняя: коммит локально, **не пушим**. Дальше — Фаза 4
(основной UI на уже поднятом каркасе) или Фаза 6 (токены).

## 2026-07-19 — Фаза 3: все адаптеры + заглушки + test-source/doctor (СДЕЛАНО; AC-3 закрыт)

Порт 1:1 с Python. Новые модули `mangadl-core/src/sources/`:
- `remanga.rs` — JSON API: ветки по издателю, главы страницами по 100,
  развороты (список списков) разворачиваются, Referer на картинки.
- `inkstory.rs` — v2 API: name-словарь (ru→en→original), slug→uuid-резолв,
  `num` (700.0→"700", 12.5→"12.5"), команды по branchId.
- `mangadex.rs` — REST v5, **unverified** (из этой сети гео-заглушка/400):
  фид с пагинацией по 500, команда из relationships, branch = язык.
- `mangahub.rs` — HTML-скрапинг на `scraper` (вместо регэкспов, поведение 1:1).
- `shikimori.rs` — meta-only (`can_download=false`), свой UA MangaAggregator/1.0.
- `stubs.rs` — 8 заглушек из ТЗ (NotImplemented, видны в реестре).
- Общие хелперы (`py_str`/`py_str_or_empty`/`str_or_empty`/`base_client`)
  вынесены в `sources/mod.rs`; serde_json с `preserve_order` (порядок ключей
  как dict в Python — «первое название» MangaDex).

Реестр: полный порядок Python (19 id), статусы/notes/lang 1:1. `devtools.rs` —
headless-прогон pipeline (SiteTestReport из TESTING §1; его же возьмёт QA-панель
Фазы 5). CLI: `test-source <id> <query>` (JSON-отчёт + exit-код, DoD-2) и
`doctor` (search «naruto» по всем: stub→skip, unverified→warn, exit≠0 при
падении verified).

Тесты: **70 зелёных** (было 48): golden-фикстуры с живых API 2026-07-18
(`fixtures/remanga|inkstory|mangahub|shikimori/*`), mangadex — синтетика по
спецификации API v5 (сеть блокирует), + порт test_parsers.py (`_num`, флаттен
разворотов, mangahub-парсеры на синтетике, book_name). fmt/clippy/test зелёные.

**Live-прогон test-source (DoD-2) и сверка с Python:**
- remanga — полный pipeline OK (search→6 глав→40 стр→скачка, webp 105КБ).
- senkuro — полный pipeline OK (jpg). shikimori — meta-only OK.
- inkstory — search/chapters/pages OK; скачка отдаёт **обфусцированные байты**
  (application/octet-stream, не картинка; Referer не помогает) — у Python
  байт-в-байт то же → бэклог «расшифровка CDN inuko».
- mangalib — search/chapters/pages OK; первая страница Berserk Memorial 403/404
  на всех CDN из этой сети (Python идентично: servers[0], без Referer) —
  разобраться на Фазе 7 (фолбэк по серверам/Referer).
- mangahub — **сайт увёл список глав в JS** (0 глав; Python-эталон сегодня тоже
  0) — вёрстка сменилась после верификации Python-адаптера; новый подход в
  бэклог, порт зафиксирован 1:1.
- mangadex — HTTP 400/гео-заглушка на этой сети (потому и unverified) — warn.
- doctor: 10 verified ok; animelib «пустой поиск naruto» — FAIL, у Python
  так же (особенность каталога аниме, не порта); exit-код работает.
- Паритет `search «берсерк»` (полный прогон): группы, числа (50/50/35) и best
  (senkuro) **идентичны Python**, включая текст ошибки mangadex.

Git-политика прежняя: коммит локально, **не пушим**. Дальше — Фаза 4
(Tauri + Svelte-фронт) или Фаза 1b-хвост не требуется (закрыт ранее).

## 2026-07-18 — Фаза 1b: spike AVIF-декода (СДЕЛАНО; AC-1b закрыт, решение зафиксировано)

**Desktop — AVIF→JPEG работает.** dav1d 1.5.1 собран на этой машине из
исходников под MSVC (pip meson+ninja, `-Denable_asm=false` — nasm не нужен,
static). Подключение к `dav1d-sys` без pkg-config — env-переопределения
`system_deps` (`SYSTEM_DEPS_DAV1D_*`). Тест `avif_converts_to_valid_jpeg`
(ravif-энкод → dav1d-декод → JPEG) — **зелёный на Windows**. Рецепт:
`docs/AVIF-BUILD.md`. Хвост AC-1 «AVIF→JPEG на эталонной картинке» закрыт.

**Android — зафиксирован fallback** (ARCHITECTURE §11.2 обновлён): хранить
оригинал AVIF без конвертации; конвертация остаётся опцией фичи `avif`
(вернёмся на Фазе 7, если соберём dav1d под NDK — meson-кросфайл, не блокер).
Фича `avif` по умолчанию выключена: обычная сборка/тесты без C-зависимостей.

CI: в job `rust` добавлен шаг `test avif (dav1d)` — на ubuntu dav1d из apt
(`libdav1d-dev`), `cargo test -p mangadl-core --features avif`. Подтвердится
следующим push (сейчас пушить нельзя — политика «коммитим локально»).

**Итог: Фазы 0, 1, 1b, 2 закрыты полностью.** Дальше — Фаза 3 (remanga/
inkstory/mangahub/mangadex/shikimori/stubs пачками, каждый с parse_* и фикстурой).

## 2026-07-18 — Фаза 2: реестр + агрегатор + senkuro/*Lib (СДЕЛАНО; AC-2 и DoD-1 закрыты)

Порт 1:1 с Python. Новые модули `mangadl-core/src/`:
- `aggregator.rs` — порт aggregator.py: `normalize_title` (NFKD, дословно),
  `group` (склейка по пересечению нормализованных названий), `enrich_counts`
  (уникальные главы по (том, номер) — инвариант закреплён тестом), `best`
  (первый максимум, как Python max). Ошибки источников изолируются и
  возвращаются списком (аналог on_error) — один сбойный сайт не роняет поиск.
- `registry.rs` — реестр с порядком-приоритетом как в registry.py (subset
  Фазы 2): mangalib, senkuro, yaoilib, hentailib, ranobelib, animelib.
- `sources/senkuro.rs` — GraphQL-адаптер; чистые `parse_search/chapters/pages`
  + `pick_title` (RU→EN→первый) работают на сыром тексте ответа.
- `sources/liblib.rs` — семейство *Lib: порт liblib.py + среза api.py/models.py
  (каталог, главы с «грязными» ветками/командами, страницы с причинами пустоты
  Unreleased/Locked/AuthRequired, imageServers с фолбэками, build_image_url,
  нормализация Bearer-токена).
- `tokens.rs` — tokens.json в `~/.mangalib_downloader` (тот же файл, что у
  Python — токены переезжают без перелогина).
- `mangadl-cli` — команды `sources` и `search <query> [--sources id1,id2]`,
  формат вывода как у Python-CLI (для сверки паритета).
- `http.rs`: `query` теперь пары `&[(String,String)]` — *Lib-API требует
  повторяющиеся ключи (`fields[]`).

Тесты: 48 зелёных (было 22). Порт test_aggregator.py (5 шт.) + инвариант
уникальных глав, реестр (порядок/фильтр/switch), токены (roundtrip + грязные
данные), senkuro pick_title/GraphQL-ошибки, liblib (токен, url, locked/
unreleased/auth, грязные ветки) + **golden-фикстуры** с живых API 2026-07-18
(`fixtures/senkuro/*`, `fixtures/liblib/*`: Берсерк 400 глав, Berserk Memorial,
imageServers) — офлайн-парсер-тесты по TESTING §4.

**DoD-1 (сверка с Python, 5 эталонных тайтлов, те же источники):**
berserk (2 сайта, 1/1, best mangalib), naruto (702/700, best mangalib),
one piece (1194/1189/15, best mangalib), атака титанов (140/14/1/0, best
senkuro, mangalib отдал AuthRequired на обеих сторонах), тетрадь смерти
(117/111/2, best senkuro). **Совпадение 5/5 — источники, числа, best.**

`cargo fmt --check`, `clippy --workspace -D warnings`, `cargo test` — зелёные.
Новая зависимость ядра: `unicode-normalization` (pure Rust, NFKD как в Python).

Дальше — Фаза 3 (remanga/inkstory/mangahub/mangadex/shikimori/stubs) или 1b
(AVIF/NDK spike).

## 2026-07-18 — Фаза 1: контракт + движок в mangadl-core (СДЕЛАНО; AC-1 закрыт, кроме AVIF → Фаза 1b)

**Git-политика (просьба пользователя 2026-07-18): коммитить локально, на GitHub
пока НЕ пушить** (последний push с Фазой 1 уже ушёл и CI по нему зелёный).

Порт ядра 1:1 с Python (паритет прежде красоты). Новые модули `mangadl-core/src/`:
- `source.rs` — трейт `MangaSource` + DTO `SearchResult/ChapterInfo/PageInfo`
  (serde, `label()`), `SourceStatus`. Дословно по ARCHITECTURE §2.
- `error.rs` — `SourceError` (thiserror): Http/Parse/AuthRequired/Locked/
  Unreleased/NotImplemented + явный `Io` (в Python это OSError).
- `config.rs` — константы config.py 1:1 (RPS, ретраи, таймауты, quality).
- `http.rs` — порт ratelimit.py: `rate_limiter` (governor, burst=ceil(rps)),
  `parse_retry_after` (секунды/HTTP-дата, потолок 120с), `request_with_retries`
  (429/5xx, Retry-After, экспонента 1.6^n, 429 без подсказки ≥5с, ретраи
  транспортных ошибок). `RetryPolicy` с Default=Python (тесты дают малые паузы).
- `convert.rs` — `detect_ext` (magic-байты, порт `_detect_ext`) + `to_jpeg`
  (image). AVIF-декод за фичей `avif` (dav1d) — см. «Известное» ниже.
- `package.rs` — `safe_name` + `make_cbz` (zip, STORED) — порт packager.py.
- `storage.rs` — трейт `OutputStorage` (ARCHITECTURE §11.1) + `FsStorage`;
  ядро пишет на диск только через трейт (Android SAF станет второй реализацией).
- `download.rs` — `download_chapter_pages`: Semaphore+join_all, лимитер картинок,
  per-request заголовки (Referer), имена `NNN.ext` по сигнатуре, прогресс-колбэк.

Тесты (22, все зелёные; wiremock как mock-сервер из TESTING §5):
429+Retry-After (реальное ожидание), экспонента 5xx, отказ после max_retries,
404 без ретраев, token-bucket не превышает RPS (замер), parse_retry_after (4),
detect_ext на magic-байтах, PNG/WebP→JPEG валидный, скачка 2 страниц с Referer +
раскладка original/ + CBZ, битая страница роняет скачку (как gather).

`cargo fmt --check`, `clippy -D warnings`, `cargo test` — зелёные.

**Известное / хвосты AC-1:**
- [ ] AVIF→JPEG: код готов (`to_jpeg` формат-агностичен), тест за фичей `avif`,
  но dav1d на этой машине не собран (нет pkg-config/системной либы) — это ровно
  spike Фазы 1b. reqwest 0.13: фича `query` нужна для `.query()` (добавлена).
- [x] Android-изоляция: **подтверждена CI 2026-07-18** — job `android-core`
  (`cargo check -p mangadl-core --target aarch64-linux-android`) зелёный
  (run 29658378711). aws-lc-sys под NDK собрался, TLS менять не нужно.
- ponytail: backon в ретраях не используется (ручной цикл = построчный паритет
  с Python); get_json/get_text-обёртки появятся с первым источником (Фаза 2).

Дальше — Фаза 1b (AVIF/NDK spike) или Фаза 2 (реестр + агрегатор + senkuro/liblib).

## 2026-07-18 — Фаза 0: каркас cargo workspace (СДЕЛАНО, AC-0 зелёный)

Пользователь дал «да» на исполнение — спека в работе. Создан `mangadl/`:
- Крейты `mangadl-core` (lib, без Tauri), `mangadl-cli`, `mangadl-tauri` (bin) —
  компилируются; cli/tauri зависят от core.
- Версии зафиксированы: Rust 1.96 stable (`rust-toolchain.toml`, MSRV в
  workspace), крейты STACK.md подключены к core и запинены в `Cargo.lock`
  (tokio 1.53, reqwest 0.13.4 rustls, serde, thiserror 2, governor 0.10,
  scraper, image 0.25, zip 8, tracing, chrono, directories, backon).
  Внимание: в reqwest 0.13 фича называется `rustls`, не `rustls-tls`.
- CI `.github/workflows/ci.yml`: fmt-check + clippy `-D warnings` + build + test
  на PR/push (paths-фильтр `mangadl/**`).
- **ponytail:** зависимость `tauri` отложена до Фазы 4 (`cargo tauri init`) —
  пустому крейту вебвью-стек не нужен.
- Проверено локально: `cargo build`, `cargo clippy -D warnings`, `cargo fmt
  --check`, `cargo test` — зелёные. **AC-0 выполнен.**

Дальше — Фаза 1: `source.rs` (трейт+DTO), `error.rs`, `http.rs`, `convert.rs`,
`package.rs`, `download.rs` + mock-тесты (AC-1).

## 2026-07-18 — Спека миграции на Tauri + Rust (черновик на утверждение)

Собрана через graphify (граф кодовой базы: 330 AST-узлов, god-nodes = мультисорс-
контракт) + spec-pilot (порядок: интервью→спека→делегирование→проверка). Документы
в `spec/migration-tauri-rust/`: README, PRD, STACK, ARCHITECTURE, TZ, TESTING,
MIGRATION-PLAN. Ключевое: целевая crate-раскладка (ядро отдельно от Tauri), трейт
`MangaSource` 1:1 с Python, **кастомные тест-инструменты** (per-site GUI-режим со
switcher’ом, `doctor` health-чек, CLI `test-source/test-all/record`, golden-фикстуры,
mock-сервер). **Статус: НЕ УТВЕРЖДЕНО — код не переписывается до явного «да»**
(spec-pilot Гард 2). Открытые вопросы — PRD §7 (фронт-фреймворк, целевые ОС, судьба
токен-окна).

## 2026-07-18 — Мультисорс-ядро + захват токенов

### Сделано
- **Разведка 20 сайтов** из ТЗ — см. `docs/SITES.md` (эндпоинты, статусы).
- **Мультисорс-ядро** `mangalib_dl/sources/`:
  - `base.MangaSource` — единый контракт (search/get_chapters/get_pages) + DTO.
  - `registry.py` — переключение между источниками по id.
  - `aggregator.py` — поиск по всем, группировка одинаковых тайтлов, выбор
    источника с максимумом уникальных глав («самый актуальный»).
  - `download.py` — скачивание страниц по абсолютным URL.
  - `cli.py` — `search` / `download` / `sources`.
- **Адаптеры (verified):** mangalib, yaoilib, hentailib, ranobelib, animelib
  (семейство *Lib на общем `api.cdnlibs.org`), remanga, senkuro, inkstory/manga.ovh,
  mangahub. **unverified:** mangadex (из этой сети блок). **meta-only:** shikimori.
- **Заглушки (разведаны):** readmanga, mangabuff, newmanga, desu, mangapoisk,
  comx, mangaplus, webtoons — видны в реестре со статусом `stub` и заметкой.
- **Dev-окно захвата токенов** `token_window.py` (QtWebEngine): логин на сайте →
  перехват `Bearer` из запросов + запасной разбор localStorage → `tokens.json`.
- **Тесты** `tests/` — 12 passed (нормализация, группировка, выбор best, парсеры).
- **api.py** параметризован `api_base`/`site_id` — обратно совместимо (старый
  MangaLib UI/CLI работают без изменений).
- **Документация**: CLAUDE.md, docs/SITES.md, docs/ARCHITECTURE.md.

### Проверено вживую
- Кросс-сайт группировка «Берсерк»: senkuro+inkstory → best senkuro (50 гл.).
- Полный путь скачивания через Senkuro: search→chapters(700)→pages(24)→файлы на диск.
- Старые модули MangaLib импортируются и конструируются с дефолтами.

### Дальше (не сделано)
- [ ] Реализовать адаптеры-заглушки (начать с webtoons/readmanga — доступны).
- [ ] Проверить mangadex/newmanga/desu/mangapoisk на не-заблокированной сети.
- [ ] Мультисорс в UI (сейчас UI трогать нельзя — только CLI).
- [ ] Кэш результатов поиска (повторный enrich дорогой).
- [ ] Порог похожести названий (rapidfuzz), если склейка начнёт мешать.
- [ ] Решение по стеку — см. раздел ниже / отдельное предложение.

## Ранее
- MangaLib-загрузчик: PySide6 GUI + CLI, ветки перевода, CBZ, ретраи. (см. git)
