# ARCHITECTURE.md — как устроен MangaDL

Актуальная (as-built) архитектура Rust-версии. Cargo workspace `mangadl/`:
три крейта + Svelte-фронт.

## Слои

```text
        Svelte UI (Поиск / Тайтл / Загрузки / Настройки / QaPanel)
                    │  Tauri IPC (mangadl-tauri/src/commands.rs)
            ┌───────▼────────┐
            │   Aggregator   │  search_all → group → enrich_counts → best
            └───────┬────────┘
            ┌───────▼────────┐
            │    Registry    │  id → адаптер (14 источников, порядок = приоритет)
            └───────┬────────┘
      ┌─────────────┼──────────────┬─────────────┐
  LibSource     ReMangaSource  SenkuroSource  …  ← реализации трейта MangaSource
      └─────────────┴──────────────┴─────────────┘
       search() / get_chapters() / get_pages()   ← единый контракт (source.rs)
                    │
   http.rs (лимитер+ретраи) · bridge.rs (headless) · tokens.rs (авторизация)
                    │
   service.rs (оркестрация глав) → download.rs (страницы/ZIP) →
   convert.rs (JPG/AVIF) → package.rs (CBZ) → storage.rs (OutputStorage)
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

DTO: `SearchResult` (тайтл на сайте), `ChapterInfo` (том/номер/имя/команда/
ветка), `PageInfo` (index, url, headers — напр. Referer). Ошибки —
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

Оркестрация выбранных глав: раскладка
`<тайтл>/<источник>/<глава>/original|converted/` + CBZ
`<глава> [original|converted].cbz`; skip-existing (докачка); прогресс-колбэк;
отмена между главами; отчёт done/locked/unreleased/failed/skipped. Ошибка
главы не прерывает остальные. Предохранитель: **0 страниц = failed** (а не
«тихо пусто»). Пишет только через `OutputStorage`.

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
app external files dir), `app_bootstrap`. За фичей `devtools`:
`dev_run_site_test`, `dev_record`, `dev_doctor`, `open_login`/`login_sources`.
Релиз собирается `--no-default-features` — без QA-панели и окна логина.
Формы JSON закреплены IPC-контракт-тестами (`tests/ipc_contract.rs`) — фронт и
ядро не разъедутся.

## Фронт (`ui/`, Svelte 5 + Vite)

- **Поиск** — карточки сгруппированных тайтлов («⭐ лучший: N гл.», разворот по
  сайтам, дедуп изданий по source_id, ошибки источников свёрнуты).
- **Тайтл** — мастер-деталь: switcher источника, фильтр ветки перевода
  («авто» = уникальные главы), выбор глав, свой `VirtualList` без зависимостей.
- **Загрузки** — прогресс главы/страницы, отмена, итоговый отчёт.
- **Настройки** — папка, CBZ/convert/skip-existing (localStorage), токены +
  кнопки «🔓 войти» (dev-сборка).
- `ui/dist` вшивается в бинарь при компиляции крейта: после правок фронта —
  `npm --prefix ui run build` и `touch crates/mangadl-tauri/src/lib.rs`.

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

1. **Юнит/golden**: чистые `parse_*` каждого адаптера на фикстурах
   `fixtures/<source>/` (снятых с живых API через `record`).
2. **Mock-сервер (wiremock)**: ретраи/429/Retry-After, скачка, service
   (раскладка, CBZ, skip-existing, отмена).
3. **IPC-контракт**: формы JSON команд/событий.
4. **Live**: CLI `test-source <id> <query>` (полный pipeline, JSON-отчёт,
   exit-код), `test-all [--verified-only]` (stub→skip, unverified→warn,
   exit≠0 только по verified), `doctor` (health-чек поиском), `record`
   (снять фикстуры); смоук `MANGADL_LIVE=1 cargo test --test live_smoke`.
5. **QA-панель в GUI** (`MANGADL_MODE=site-test` / Ctrl+Shift+D, фича
   `devtools`): per-site прогон по шагам (search/chapters/pages/download),
   тайминги, превью первой страницы, «Save as fixture», вкладка «Здоровье
   источников».

CI: `ci.yml` — офлайн-гейт (fmt, clippy -D warnings, build, test, avif-тест на
dav1d из apt, `cargo check` под aarch64-linux-android). `nightly.yml` — живая
матрица `test-source` + `doctor`; падение сайта — сигнал, не блок PR.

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
