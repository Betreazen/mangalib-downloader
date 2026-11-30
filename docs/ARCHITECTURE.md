# ARCHITECTURE.md — как устроен MangaDL

Актуальная (as-built) архитектура Rust-версии. Cargo workspace `mangadl/`:
крейты + React-фронт (S2).

## Слои

```text
   Svelte UI: Поиск / Тайтл / Библиотека / Читалка / Кабинет / Топ-100 /
              Загрузки (очередь) / Настройки / QaPanel
                    │  Tauri IPC (mangadl-tauri/src/commands.rs)
      ┌─────────────┼──────────────┬──────────────┐
  Aggregator   Library+Reader   Tracker         Top
  (поиск,      (библиотека на   (новые главы,   (сводный топ-100,
   best)        диске, чтение)   автодокачка,    кэш 24 ч)
                                 план докачки)
      └─────────────┴──────┬───────┴──────────────┘
            ┌──────────────▼─┐
            │    Registry    │  id → адаптер (14 источников, порядок = приоритет)
            └───────┬────────┘
      ┌─────────────┼──────────────┬─────────────┐
  LibSource     ReMangaSource  SenkuroSource  …  ← реализации трейта MangaSource
      └─────────────┴──────────────┴─────────────┘
   search() / get_chapters() / get_pages() [+ catalog_top]  ← контракт source.rs
                    │
   http.rs (лимитер+ретраи) · bridge.rs (headless) · tokens.rs (авторизация)
                    │
   service.rs (оркестрация глав) → download.rs (страницы/ZIP) →
   convert.rs (JPG/AVIF) → package.rs (CBZ) → storage.rs (OutputStorage)
                    │
        Library/ на диске — единственный источник правды
```

Ядро `mangadl-core` не знает про Tauri и платформу: вывод — только через
трейт `OutputStorage` (десктоп/Android = `FsStorage` в разные корни), браузер —
только через трейт `HeadlessBridge`. CLI `mangadl-cli` ходит в то же ядро.

## Контракт источника (`source.rs`) — god-nodes

Менять только осознанно: на этих типах сидят все адаптеры, агрегатор, сервис,
IPC и фронт.

```rust
trait MangaSource {        // + id/name/base_url/status/can_download
    async fn search(&self, query, limit) -> Result<Vec<SearchResult>>;
    async fn get_chapters(&self, manga_id) -> Result<Vec<ChapterInfo>>;
    async fn get_pages(&self, manga_id, chapter) -> Result<Vec<PageInfo>>; // абсолютные URL
}
```

Плюс **опциональный** `catalog_top(limit) -> Vec<CatalogEntry>` (каталог по
рейтингу для топ-100): дефолт трейта — `Err(NotImplemented)`, реализуют только
mangalib, remanga, senkuro. Остальные 11 адаптеров метод не трогают.

DTO: `SearchResult` (тайтл на сайте), `ChapterInfo` (том/номер/имя/команда/
ветка), `PageInfo` (index, url, headers — напр. Referer), `CatalogEntry`
(рейтинг + шкала + голоса). Ошибки —
`SourceError`: `Http/Parse/Io/AuthRequired/Locked/Unreleased/NotImplemented`.
`Locked`/`Unreleased` — платные и невышедшие главы: помечаются в отчёте, не
роняют скачку остальных.

## Реестр (`registry.rs`)

Единая точка «какие сайты умеем»: `entries()` — метаданные + фабрика,
`create_source(id, token)` — переключение по id, `source_meta()` — сводка для
UI/CLI. Заглушек нет: все 14 источников реализованы. Статус `Verified` /
`Unverified` — честность live-подтверждения из CLI (у mangahub/newmanga
CLI-путь ограничен мостом — см. ниже).

## Агрегатор (`aggregator.rs`)

1. `search_all` — параллельный опрос источников; каждый источник живёт в своей
   задаче с таймаутом, ошибки собираются списком (один сбойный сайт не роняет
   поиск). newmanga исключён из «поиска по всем» (его поиску нужен мост, а окно
   моста во время IPC ломает ответ) — открывается адресно.
2. `group` — склейка результатов одного тайтла по пересечению нормализованных
   названий (`normalize_title`: NFKD, без пунктуации/регистра).
3. `enrich_counts` — где поиск не отдал число глав, тянет `get_chapters` и
   считает **уникальные** главы.
4. `best` — максимум глав; его и качаем.

**Инвариант свежести: «актуальнее» = больше уникальных глав по (том, номер)**,
не по строкам веток. Закреплён тестом.

## Служба скачки (`service.rs`)

Оркестрация выбранных глав: раскладка `Library/<Тайтл>/<Глава>/NNN.jpg`
(канонический JPEG q95, оригинал удаляется после верификации), `manga.json`
создаётся/дополняется через `library.rs`; CBZ — только при включённой
настройке (деф. выкл). Skip-existing (докачка) считается **по ключу
(том, номер)**, а не по имени папки: другой источник зовёт ту же главу иначе.
Прогресс-колбэк; отмена между главами; отчёт done/locked/unreleased/failed/
skipped. Ошибка главы не прерывает остальные. Предохранитель: **0 страниц =
failed** (а не «тихо пусто»). Страницы пишет только через `OutputStorage`
(SAF-абстракция), метаданными владеет `library.rs` (обычная ФС).

## Скачивание страниц (`download.rs`)

- `fetch_full_bytes`: сверка с `Content-Length` + до 3 ретраев обрыва тела +
  внятная ошибка (CDN comx любит рвать большие ответы).
- Таймаут — `read_timeout` (пауза чтения), а не тотальный: большие главы не
  режутся по времени.
- Битая страница логируется и **не роняет главу** (mangadex отдаёт 404 на
  отдельные страницы).
- comx: глава приходит **ZIP-архивом** — распаковывается здесь же в обычную
  раскладку страниц.
- Имена `NNN.ext` — расширение по сигнатуре байтов (magic), не по URL.

## Библиотека на диске (`library.rs`, `reader.rs`) — источник правды

Нет БД и скрытого состояния: библиотека = папки, метаданные = json рядом
с контентом. Кабинет, читалка, трекер и экспорт — проекции этой структуры.

```text
<корень вывода>/Library/
  <Тайтл (safe-имя)>/
    manga.json        title, norm_title, sources{id→manga_id}, chapter_sources{ключ→id}, cover_url
    state.json        tracked, progress, read{}, bookmarks{}, reader{} — у каждой записи updated_at
    <Том 1. Глава 1>/ 001.jpg … канонический JPEG q95
```

- `Library` (`new/ensure_title/read_meta/read_state/write_state/
  record_chapter_source/remove_bookmark/export/import`) — единственная точка
  доступа; `state.json` пишется **только атомарно** (tmp+rename) под глобальным
  мьютексом.
- `merge_states` — чистая функция: поштучно по ключам побеждает больший
  `updated_at`, ни одна сторона не удаляет чужие записи (тесты на конфликтах).
- Ключ главы — `"<том>-<номер>"`, тот же инвариант (том, номер), что в
  агрегаторе.
- `chapter_sources` в `manga.json` помнит, с какого сайта пришла каждая
  глава, — на этом стоит докачка после импорта (см. `plan_restore`).
- Глава качается в стейджинг `<Глава>~part` и переименовывается в финальное
  имя только целиком (`storage::PART_SUFFIX`): папка главы существует ⇔ глава
  полная. Обрыв/крэш оставляет лишь `~part`-хвост — скан его игнорирует,
  следующая скачка сносит; skip-existing не может «запомнить» полуглаву.
- `reader.rs` — тонкий слой над библиотекой: `scan`, `chapter_list`
  (сортировка по (том, номер)), `chapter_pages`, `detect_webtoon` (медиана
  h/w > 2.5 по сэмплу первых страниц). Картинки идут в webview **не через
  IPC-base64**, а через asset protocol (`convertFileSrc`) со scope только на
  `Library/`: стриминг с диска и одинаково работает на Windows и Android.
- Экспорт/импорт состояния — один json на всю библиотеку; импорт делает merge
  или создаёт тайтл-заглушку (manga.json + state.json без глав), которую
  кабинет показывает как «не скачан».

## Трекер и докачка (`tracker.rs`)

- `check_title` / `check_all` — для tracked-тайтлов: `get_chapters` по каждому
  источнику из `manga.sources`, множество (том, номер) минус скачанные папки =
  новые главы; качаются с источника, где новых больше (логика best). Ошибка
  сайта не прерывает обход остальных (тест). Планировщик (старт + интервал
  N часов + «проверить сейчас») живёт в Tauri, ядро планировщика не содержит.
- `plan_restore` — план докачки после импорта: по `chapter_sources` строит
  задания «(source_id, manga_id, главы)», главы без метки берёт с best;
  сбойный сайт уходит в warn, план не рвётся.
- v3 (S3 §6.3): `TrackOpts { action: Download | Notify, only }` — «качать
  или только сообщить» (решает `autodl::decide` S4) и фильтр источников
  (клиент пропускает сайты, которые проверяет сервер).
  `pending_from_hint(lib, dir, keys)` — новые главы по подсказке серверного
  трекера без похода на сайт.

## Топ-100 (`top.rs`)

`collect` (параллельный опрос `catalog_top` у mangalib/remanga/senkuro, ошибки
в warn) + `build_top` — чистая функция: нормализация оценок к 10, группировка
между сайтами по `normalize_title` + альт-названия, байесовский балл
`v/(v+m)·R + m/(v+m)·C` (m = 1000). Кэш `topcache.json` в app-dir: показ
мгновенный, обновление в фоне при возрасте >24 ч или по кнопке. Сбой сайта →
топ строится по остальным. mangadex в топе не участвует (гео-блок).

## HTTP (`http.rs`)

Токен-бакет (governor) на RPS с burst; `request_with_retries`: 429/5xx +
`Retry-After` (секунды и HTTP-дата, потолок), экспоненциальная пауза, ретраи
транспортных ошибок. Константы — `config.rs`.

## Headless-мост (`bridge.rs` + `mangadl-tauri/src/headless_bridge.rs`)

Для шагов, которые нельзя сделать голым HTTP (JS-рендер, анти-бот):

- Ядро объявляет трейт `HeadlessBridge` + `NoBridge` (CLI: внятная ошибка
  «нужен headless-режим») + глобальную точку `set_global`/`global` — сигнатуры
  `MangaSource` не тронуты.
- `WebviewBridge` в Tauri: окно `bridge` (видимое, в углу — в скрытом WebView2
  ленивые SPA-компоненты не рендерятся), навигация + init-скрипт, запрос как
  структурный `FetchSpec` (CSP сайтов режет eval), результат возвращается
  через **`document.title` чанками** (IPC из удалённых страниц не работает).
- Потребители: **mangahub** — рендер списка глав; **newmanga** — поиск скрейпом
  фронт-каталога `/titles?query=` (API-поиск за SmartCaptcha). Остальные шаги
  обоих сайтов — обычный reqwest.

## Токены (`tokens.rs` + `mangadl-tauri/src/token_capture.rs`)

`tokens.json` в `~/.mangalib_downloader/` (`{source_id: token}`). Захват — окно
логина в приложении (фича `devtools`): `LOGIN_URLS` по источникам, в страницу
инъектируется опросчик `localStorage`/`sessionStorage`/cookie на `eyJ…`-JWT,
находка сохраняется и эмитится `token://captured`. Capability
`capabilities/login.json` разрешает IPC **только доменам LOGIN_URLS**.
newmanga — не JWT, а Basic «логин:пароль». Ручная вставка Bearer — запасной
путь (Настройки).

## Tauri-оболочка и IPC (`commands.rs`)

Команды: `search_all`, `enrich_title`, `get_chapters`, `download_chapters`
(события `download://progress`) + `cancel_download`, `list_tokens` (только id —
сами токены фронту не отдаются) / `save_token` / `clear_token`,
`default_output_dir` / `pick_output_dir` (desktop — нативный пикер; Android —
app external files dir), `app_bootstrap`; библиотека и v2-модули —
`library_list`, `library_title`, `reader_pages`, `state_get` / `state_patch` /
`remove_bookmark`, `tracker_check_now` / `tracker_status`, `state_export` /
`state_import` (desktop; на Android — заглушки), `plan_restore`, `top_get` /
`top_refresh`. За фичей `devtools`:
`dev_run_site_test`, `dev_record`, `dev_doctor`, `open_login`/`login_sources`.
Релиз собирается `--no-default-features` — без QA-панели и окна логина.
Формы JSON закреплены IPC-контракт-тестами (`tests/ipc_contract.rs`) — фронт и
ядро не разъедутся.

## Фронт (`ui/`, React 19 + Vite + Tailwind v4) — as-built (S2)

Спека — docs/superpowers/specs/2026-11-29-v3-s2-react-frontend-design.md,
интерфейс — v3/UI-SPEC.md и макеты v3/mockups/. Отчёты этапов — v3/reports/S2-*.

- **Слой IPC** (`src/ipc/`): один типизированный список команд и событий
  (`api.ts`: `Commands` = [аргументы, ответ], `Events`), адаптер Tauri
  (`tauri.ts`: только `invoke`/`listen`) и фейк со сценариями (`fake/`,
  `?fake=default|new-user|empty|offline|site-errors|slow|downloading|remote`,
  `&still` — замереть, `&theme=light`; `npm run dev:fake`). Фейк грузится
  только в `--mode fake` и в прод-сборку не попадает (гейт `postbuild`
  `e2e/no-fake.mjs`). `has(cmd)` прячет блоки, чьих команд нет у бэкенда:
  сейчас это только `title_details` (метода описания в ядре нет).
  DTO — зеркало Rust в `types.ts`; формы закреплены `tests/ipc_contract.rs`.
- **Данные** — TanStack Query. Ключ запроса = все входы, поэтому поздний ответ
  старого источника, тайтла или главы не подменяет текущий (вместо ручных
  защит v2). Группы ключей: `["library", root, …]`, `["auth"]`, `["settings"]`,
  `["s4", …]` (устройства, инвентарь, правила, отправленные команды —
  сбрасываются по `sync://done`), `["auto-outcomes"]` (итоги `tracker://auto`
  за сессию). Состояние тайтла — `library_title` / `state_patch` поверх БД
  аккаунта S1. Синхронизируемые настройки — `settings_get/patch`; настройки
  устройства (папка, тема первого кадра, тур) — Zustand `state/device.ts`
  в localStorage, читаются синхронно до первой записи.
- **Очередь загрузок** — Zustand `state/downloads.ts`: в памяти, FIFO, одна
  задача за раз, пауза после текущей, перестановка. Задача помнит `origin`
  («трекер», «с телефона») и `remoteId` команды S4.
- **Фон** (`app/background.ts`): Wake Lock на время скачки; трей («Проверить
  сейчас» → `tracker_check_now`, подсказка `tray_status`); уведомление о
  готовой задаче; `notify://open` (`title:<uid>` → `/title?dir=…` по uid из
  `library_title`, `about` → `/settings/about`); `auth://nick` → свежий
  `auth_status`. **Команды с других устройств:** `remote_commands_pending`
  после входа + `remote://command` → главы спрашиваются у сайта сейчас и
  выбираются `lib/remote.ts::selectChapters` (зеркало
  `remote.rs::select_chapters`, канон ключей как `chapter_key`) → задача
  очереди; итог задачи → `remote_command_report`; `remote://cancel` убирает
  не начатую. Клиентский трекер по таймеру фронт **не** крутит — это
  `autodl.rs` по правилам устройства.
- **Экраны** (`src/screens/`): Главная, Поиск, Тайтл (+ «Точнее»; устройства —
  `title/remote.tsx`), Читалка, Моё (Библиотека + Кабинет v2), Топ-100,
  Онбординг, Настройки (аккаунт и устройства, сайты и 18+, скачивание и
  правило автоскачки, читалка, приватность, о программе), QA-панель
  (ленивый чанк, только devtools). Загрузки — выдвижная панель, палитра Ctrl K.
  Без входа или ника `Shell` уводит в онбординг.
- **Роутер** — wouter со своим hash-хуком (`app/hashLocation.ts`): query живёт
  внутри hash (`#/title?dir=…`), путь всегда с ведущим «/», каждый экран
  открывается по адресу.
- **Стиль** — токены «Тушь»/«Бумага» в CSS-переменных, Tailwind v4 через
  `@theme inline`; контраст токенов проверяет `lib/contrast.test.ts`;
  читалка всегда тёмная (`.dark-reader`). Компоненты — свои поверх Radix.
- **Тесты:** Vitest (логика), Playwright против vite + фейк (сценарии, axe,
  эталоны снимков, склейка «макет | приложение» — `e2e/compare.mjs`), стенд
  S5 на .exe (`tools/e2e`; общие шаги и вход без Google — `lib/flows.mjs`;
  сценарии S2 — `smoke`, `v2-regression`, `s2-shell`, `s2-onboarding`,
  `s2-remote` с device-sim).
- `ui/dist` вшивается в бинарь при компиляции крейта: после правок фронта —
  `npm --prefix ui run build` и `touch crates/mangadl-tauri/src/lib.rs`.

Грабли фронта:

- Фейк, который **мутирует** объект, уже отданный в кэш, «не обновляет» экран:
  structural sharing TanStack Query сравнивает новый ответ со старым тем же
  объектом и оставляет прежние данные. Отдавать новые объекты.
- E2E, который пишет localStorage живому приложению, гоняется с его же
  записями: засевать «прошлый запуск» через `addInitScript` (до старта, один
  раз).
- Git Bash превращает аргумент «/» в путь Windows: маршруты скриптам
  `shots.mjs`/`compare.mjs` — без ведущего «/».
- Playwright `clock.install` подвешивает цепочки таймеров фейка — для снимков
  `setFixedTime`.
- `@tauri-apps/api` держать на минорной версии Rust-крейта `tauri` (`~2.12`),
  иначе `cargo tauri build` отказывается собирать (D57).

## Платформы

- **Windows**: exe + NSIS-инсталлер (см. README «Сборка релиза»).
- **Android**: `mobile_entry_point`, crate-type cdylib; вывод в app external
  files dir (обычный путь ФС — `FsStorage` без изменений); AVIF не
  конвертируется (fallback «хранить оригинал»). Рецепт и грабли Windows —
  `ANDROID-BUILD.md`; произвольная SAF-папка и foreground-service — follow-up.
- **AVIF**: фича `avif` (dav1d) выключена по умолчанию; desktop-сборка dav1d —
  `AVIF-BUILD.md`.

## Тестирование и QA

Пирамида (офлайн — гейт PR, live — по запросу/nightly):

1. **Юнит/golden**: чистые `parse_*` каждого адаптера (включая `parse_catalog`)
   на фикстурах `fixtures/<source>/` (снятых с живых API через `record`);
   `merge_states`, `build_top`, `detect_webtoon`, ключ главы.
2. **Mock-сервер (wiremock)**: ретраи/429/Retry-After, скачка, service
   (раскладка, CBZ, skip-existing, отмена), `tracker.check_all` и
   `plan_restore` на фейковых источниках (сбойный сайт не рвёт обход/план).
3. **IPC-контракт**: формы JSON команд/событий.
4. **Live**: CLI `test-source <id> <query>` (полный pipeline, JSON-отчёт,
   exit-код), `test-all [--verified-only]` (stub→skip, unverified→warn,
   exit≠0 только по verified), `doctor` (health-чек поиском), `record`
   (снять фикстуры); смоук `MANGADL_LIVE=1 cargo test --test live_smoke`.
5. **QA-панель в GUI** (`MANGADL_MODE=site-test` / Ctrl+Shift+D, фича
   `devtools`): per-site прогон по шагам (catalog/search/chapters/pages/
   download), тайминги, превью первой страницы, «Save as fixture», вкладка
   «Здоровье источников». Шаг `catalog` — живой регресс топ-100: у трёх
   каталожных сайтов обязан быть зелёным, остальные отвечают «каталога нет»
   без сети.
6. **E2E по `.exe`** (`mangadl/tools/e2e`, v3-S5): настоящий exe с вшитым
   фронтом, WebView2 по CDP + Playwright, сценарии-журналы со скриншотами.
   Изоляция через env: `MANGADL_HOME` (tokens/app-data/вывод/лог,
   `tokens::home_override()`), `WEBVIEW2_USER_DATA_FOLDER`. Оффлайн-режим:
   `MANGADL_E2E_MOCK=<url>` сводит реестр к одному `sources/mock.rs`
   (JSON-протокол DTO ядра). Подробности — README стенда.

CI: `ci.yml` — офлайн-гейт (fmt, clippy -D warnings, build, test, avif-тест на
dav1d из apt, `cargo check` под aarch64-linux-android). `nightly.yml` — живые
`test-source` (одна сборка, сайты по очереди) + `doctor`; падение сайта не
красит run, а ведёт одно issue `nightly-live` (комментарий — только при смене
набора сломанных сайтов, закрытие — когда всё зелёное). Не блок PR.

## v3 — что изменится (план, не as-built)

Утверждено 2026-11-29, код не начат. Подробности —
[v3/README.md](v3/README.md) и спеки `superpowers/specs/2026-11-29-v3-*`.

- **Новые крейты:** `mangadl-sync` (записи, LWW-слияние с tombstones —
  общее для клиента и сервера), `mangadl-account` (локальная БД аккаунта,
  outbox, синк, импорт v2), `mangadl-server` (axum + SQLite, Google-вход,
  CLI-админка). Во всём workspace SQLite только через rusqlite.
- **Правда о состоянии переезжает:** прогресс, read, закладки, tracked и
  настройки читалки пишутся в `accounts/<user>/account.db`, а не в
  `Library/<Тайтл>/state.json`. `TitleState` остаётся проекцией для IPC.
  Контент и `manga.json` по-прежнему в `Library/` (+ поле `uid`).
- **Токены:** `accounts/<user>/tokens.json` + синхронизация с сервером
  (AES-GCM на сервере, мастер-аккаунт для JWT-сайтов). `token_capture`
  выходит из-под `devtools`.
- **Фронт:** Svelte → React 19 + Tailwind v4 — **сделано (S2)**, см. раздел
  «Фронт» выше; Svelte удалён.

## Устройства, трей, обновления (v3, S4) — as-built

Спека — [superpowers/specs/2026-11-29-v3-s4-devices-tray-updater-design.md](superpowers/specs/2026-11-29-v3-s4-devices-tray-updater-design.md),
отчёты — `v3/reports/S4-*`. Всё общее между устройствами — **обычные
записи синка S1** с одним писателем на запись: `inventory` / `autodl` /
`autodl_rule` (пишет само устройство, key = его id), `command` (пишет
отправитель), `command_state` (получатель или сервер). Своего протокола
доставки нет: офлайн и повторы даёт outbox S1, мгновенность — SSE S3.

- **Ядро, чистая логика:** `inventory.rs` (главы тайтла отрезками по томам —
  значение записи `inventory`; `label`/`segments` для «Где лежит»;
  `decide` → `tracker::TrackAction`) и `remote.rs` (команда: `next_action`
  получателя, `select_chapters` по свежему списку сайта).
- **`mangadl-account/src/devices.rs`** (файл S4): то же поверх БД аккаунта —
  `publish` (диск → `inventory`, tombstones пропавших), `process` /
  `pending` / `sent` / `finished_unseen`, правила, `plan_hint` (подсказка
  трекера → Skip / Notify / Download). Зовут Tauri и `tools/device-sim`.
- **Сервер:** `devices.rs` — `GET /v1/devices`, `DELETE /v1/devices/{id}` и
  хук `on_device_revoked` (logout, «Выйти на нём», `admin revoke`):
  tombstones записей устройства + `cancelled` у не принятых им команд,
  `device = "server"`. `update.rs` — `/v1/update/*` = `ServeDir` из
  `MANGADL_RELEASES` (по умолчанию `releases` в рабочей папке), публично.
- **`mangadl-tauri`:** `devices.rs` (IPC устройств/инвентаря/правил/команд;
  после каждого `sync://done` разбирает команды → `remote://command|cancel`,
  тост отправителю), `autodl.rs` (`tracker://hints` → `plan_hint` → докачка
  только с сайта подсказки или тост; клиентский таймер раз в `trackerHours`,
  сайты из `TrackerStatus::covered()` пропускаются), `device_config.rs`
  (`device.json`: трей и флаги подсказок), `tray.rs`, `notify.rs` (все
  тосты + диагностика AUMID), `updater.rs` (10 с после старта и раз в сутки;
  перед установкой `hub().flush()`). На мобиле команды ПК — из `pc_stubs.rs`.
  Инвентарь публикуется из `library_list` и после `download_chapters`.
- **Порядок плагинов:** `single-instance` первым (под `MANGADL_HOME` только
  с `MANGADL_SINGLE_INSTANCE=1`), затем autostart, notification, updater,
  opener, dialog. `setup` один — `setup_app`; обработчик окна один (синк по
  фокусу S1 + трей S4).
- **Фоновые часы — в Rust** (`tokio::time`): скрытый WebView2 тормозит
  JS-таймеры. Фронт будят события.
- **Окно стартует скрытым** на Windows (`tauri.windows.conf.json`), его
  показывает `tray::setup`, если запуск не из автозапуска.
- **Релизы:** `scripts/release.ps1` → `latest.json` + `files/` (та же
  раскладка у сервера и у `tools/e2e/lib/serve-releases.mjs`), выкладка на
  tidewill и ключ — [RELEASE.md](RELEASE.md).
- **E2E:** `tools/e2e/scenarios/` (tray, notify, updater, updater-badsig,
  s4-remote), `installed-e2e.ps1` (установленная сборка + обновление),
  `remote-sim.mjs` (сервер + два device-sim).

### Сервер v3 (`mangadl-server`) — as-built, каркас

- **Модули.** Сервер = `modules()` в `src/modules.rs`. Модуль — `Module {
  name, migrations, routes, public_routes, start, on_device_revoked }`;
  встроить свой: `pub const MODULE = Module { name, routes, ..Module::EMPTY }`
  и одна строка в `modules()` (core — первым: на его таблицы ссылаются FK).
- **Миграции** — именованные шаги по модулям (`_migrations(module, name)`).
  Применённый шаг не редактируют, только добавляют новый.
- **Маршруты:** `routes` идут под проверкой версии (`X-MangaDL-Version` →
  426) и лимитами; `public_routes` — без них (`/v1/health`, `/v1/update/*`).
  Авторизация — экстрактор `AuthUser { user_id, device_id }` в обработчике
  (скользящая сессия 180 дней, в БД только SHA-256 токена).
- **Состояние** `AppState`: `db.call(|conn| …)` (одно соединение под Mutex +
  spawn_blocking), `cipher` (AES-GCM для site_token), `events`
  (`Event::RecordsChanged` — вход SSE), `now_ms()` (подменяемые часы).
- **Отзыв устройства** — только через `auth::revoke_device(tx, hooks, ctx)`:
  сессии + хуки модулей одной транзакцией (logout, `admin revoke`, S4).
- **Тесты модулей** — фича `testkit`: `TestServer::start_with_modules(|m|
  m.push(MODULE))`, `srv.session(email, device)` (сессия без Google),
  `srv.client(token).get(..)`, `mint_id_token(claims)` (тестовый RSA-ключ),
  `srv.set_now(ms)`. Пример — `crates/mangadl-server/tests/skeleton.rs`.
- **CLI:** `mangadl-server serve | admin …`; `admin dev-session` — только при
  `MANGADL_DEV=1`, печатает токен сессии.
- **Трекер и SSE (S3)** — отдельный раздел «Серверный трекер и SSE» ниже.

### Серверный трекер и SSE — as-built (S3)

Спека — `docs/superpowers/specs/2026-11-29-v3-s3-tracker-sse-design.md`
(D15, D16, D33). Путь новой главы:

```text
records tracked+title ─► tracker::tick ─► get_chapters (1 опрос на цель)
   ─► новые ключи ─► sync::store::write_as_server (kind=tracker, device "server")
   ─► Event::RecordsChanged ─► GET /v1/events «records» ─► клиент: sync_soon
   ─► синк ─► tracker_hints::take_hints ─► событие tracker://hints (S4/S2)
```

**Сервер** (`mangadl-server`):

- **`tracker/`** — модуль после `sync` в `modules()`; фоновая задача
  `start` → `tick` раз в 30 с. `targets.rs`: цели `(source_id, manga_id)`
  и подписчики `(user, uid)` пересчитываются из записей на каждом тике
  (дедуп без второй копии), отписка → tombstone, новый подписчик опрошенной
  цели → базовая запись без опроса; токен — мастер (D32) → личный
  подписчика → анонимно. `poll.rs`: очередь на сайт (пауза ≥ `gap` 1 с,
  ≤ `batch` 30 за тик), сайты параллельно, следующий опрос через 2 ч ± 20 %,
  первые опросы размазаны по интервалу. `schedule.rs` (чистые функции):
  3 × 403/429 → `down` на 6 ч → проба → ×2 до 24 ч; `NotImplemented` →
  `client`; сеть/404/AuthRequired — беда цели, сайт не трогают.
- Запись `tracker`: scope = uid, key = source_id, value `{manga_id, count,
  last, new[≤50], changed_at}`; пишется при первом опросе и при новых
  главах, не на каждом опросе. Клиентский push этого kind сервер отбрасывает.
- Таблицы: `tracker_targets` (ключи глав, next_at, fails), `tracker_sites`
  (state, strikes, until, down_ms).
- `GET /v1/tracker/status` → `{interval_ms, sites: {id: {state, until?,
  last_ok_at?}}}`; `admin tracker` — таблица сайтов и целей.
- **`events.rs`** — `GET /v1/events`: `hello {seq}`, `records {seq, device}`
  (кроме своего устройства), `resync` при отставании broadcast; heartbeat
  `: ping` 25 с; раз в 60 с проверка живых сессий устройства (отзыв
  закрывает поток). В `testkit` интервалы 300 мс.
- ENV: `MANGADL_TRACKER=0` (выкл.), `_INTERVAL_MIN`, `_GAP_MS`, `_BATCH`;
  для E2E `_TICK_MS`, `_INTERVAL_MS`.

**Клиент** (`mangadl-account`, `mangadl-tauri`):

- `events::listen` — поток `/v1/events` со своим HTTP-клиентом
  (`read_timeout` 60 с вместо общего таймаута), `Remote` на
  `records`/`resync`/`hello` с seq впереди курсора, переподключение 1 → 30 с
  ± 20 %, остановка на 401/426. `AccountHub::spawn_events` держит его для
  активного аккаунта, `Remote` → `sync_soon()`.
- `tracker_hints::take_hints` после каждого синка → `tracker://hints`
  `[{uid, source_id, manga_id, new}]`; первая встреча записи только ставит
  отметку `meta["tracker_seen:…"]`, подсказка выдаётся один раз.
- `fetch_status` + `TrackerStatus::covered()` — сайты, которые проверяет
  сервер (`ok`); клиентский таймер пропускает их через `TrackOpts.only`,
  остальные (не опрошенные, `down`, `client`, нет связи) проверяет сам.
- Ядро: `tracker::TrackOpts { action: Download | Notify, only }`,
  `pending_from_hint` — новые главы по подсказке без похода на сайт.

**Проверки:** `mangadl-server/tests/{tracker,events,tracker_sim}.rs`
(симулятор: 50 × 100 подписок, сутки виртуального времени),
`mangadl-account/tests/{events,tracker_covered}.rs`, E2E
`tools/e2e/scenarios/tracker.mjs` (протокол) и `tracker-gui.mjs` (.exe).

**Деплой** — `deploy/README.md`: musl в Docker из `git archive` проверенной
ревизии v3, systemd на 127.0.0.1:8788, блок Caddy rustcraft-web на tidewill,
бэкап БД прежним бинарём перед заменой, `.prev` для отката, мониторинг —
`deploy/status.sh` (+ обёртка `mangadl-status` по узкому sudo-правилу).

### Аккаунт и синхронизация v3 — as-built (S1)

- **Записи.** Всё мутабельное состояние — `mangadl_sync::Record {kind, scope,
  key, value?, updated_at мс, device}`; `merge` (LWW: время, потом device;
  у `title` объединяются `sources`) общий для клиента и сервера.
  `TitleState` — проекция (`mangadl_sync::title`), IPC-формы v2 прежние.
- **Клиент** `mangadl-account`: `<data>/accounts/<user_id>/account.db`
  (records, outbox, aliases, meta) + `tokens.json` (эффективные токены:
  личный, иначе мастер). `put_local` ставит время сам (`max(now, текущее+1)`),
  `merge_in` — чистый LWW (пулл, импорт v2). `SyncClient::sync` — цикл, пока
  есть outbox или `more`; алиасы склейки переписывают uid в БД, а
  `account_hub` — в `manga.json` (`Library::set_uid`).
- **Тайтл = `uid`** (UUIDv7) в `manga.json`; v2-тайтлы получают его
  `Library::ensure_uids` / при первом обращении. Папка не переименовывается.
- **Tauri** (`account_hub.rs`): глобальный активный аккаунт, `tokens()` для
  источников, цикл синка (старт, правка + 2 с, фокус, 2 мин, пауза до 5 мин
  при ошибке → `sync://done`). Без входа state-команды и токены работают по
  v2 (`state.json`, `~/.mangalib_downloader/tokens.json`).
- **Вход** (`auth.rs`): системный браузер + loopback `127.0.0.1:0` + PKCE →
  id_token → `/v1/auth/google`. Сессия — `session_store` (Credential
  Manager; под `MANGADL_HOME` — файл в папке аккаунта).
- **ENV клиента:** `MANGADL_SERVER` (адрес сервера), `MANGADL_HOME`
  (изоляция данных), `MANGADL_GOOGLE_CLIENT_ID`/`_SECRET` (runtime или при сборке).
- Ручной прогон двух клиентов против локального сервера — [v3/S1-SIM.md](v3/S1-SIM.md).

## Как добавить источник

1. `mangadl-core/src/sources/<id>.rs`: константы `ID/NAME/BASE_URL/NOTES`,
   структура с `Client`, чистые `parse_search/parse_chapters/parse_pages`
   (работают на тексте ответа — тестируемы офлайн), impl `MangaSource`.
2. Запись в `registry.rs::entries()` (место в списке = приоритет поиска).
3. Фикстуры: `cargo run -p mangadl-cli -- record <id> "<query>"` →
   юнит-тесты `parse_*` в модуле.
4. Live-проверка: `test-source <id> "<query>"`; статус `Verified` — только
   после живого полного pipeline.
5. Если сайту нужен логин — добавить URL в `token_capture::LOGIN_URLS`;
   если нужен браузер — использовать `bridge::global()` (как mangahub).
