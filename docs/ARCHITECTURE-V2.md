# ARCHITECTURE-V2.md — целевая архитектура MangaDL

Документ «to-be»: как приложение устроено после фаз Ф1–Ф4
(`spec/reader-cabinet-top100/TZ.md`). Парный к as-built `ARCHITECTURE.md` —
по мере сдачи фаз соответствующие разделы переезжают туда, этот документ
сокращается и в конце удаляется.

## Целевые слои

```text
   Svelte UI: Поиск / Тайтл / Загрузки / Настройки / QaPanel   (как сейчас)
            + Библиотека / Читалка / Кабинет / Топ-100          (новое)
                        │  Tauri IPC (commands.rs)
      ┌─────────────────┼───────────────────┬───────────────┐
  Aggregator        Library+Reader       Tracker           Top
  (поиск, best)     (библиотека,         (новые главы,     (сводный топ,
   как сейчас        прогресс, чтение)    автодокачка)      кэш 24ч)
      └────────┬────────┴──────────┬────────┴───────┬───────┘
           Registry (14 источников; у 3–4 появляется catalog_top)
                        │
        MangaSource: search / get_chapters / get_pages
                     + catalog_top (опционально, деф. NotImplemented)
                        │
   http.rs · bridge.rs · tokens.rs                 (без изменений)
                        │
   service.rs → download.rs → convert.rs (канонический JPEG) → storage.rs
                        │
              Library/ на диске (единственный источник правды)
```

Принципы не меняются: вся логика — в `mangadl-core` (тестируется офлайн),
Tauri — тонкие команды, UI — отображение. Новые модули не знают про
конкретные сайты (ходят через Registry/трейт), один сбойный сайт не роняет
ни трекер, ни топ.

## Библиотека на диске — центр системы

Ключевой сдвиг v2: **диск — единственный источник правды**. Нет БД и
скрытого состояния: библиотека = папки, метаданные = json рядом с контентом.
Всё остальное (кабинет, читалка, трекер, экспорт) — проекции этой структуры.

```text
<корень вывода (настройка, как сейчас)>/Library/
  <Тайтл (safe-имя)>/
    manga.json        идентичность: title, norm_title, sources{id→manga_id}, cover_url
    state.json        мутабельное: tracked, progress, read{}, bookmarks{}, reader{}
    cover.jpg
    <Том 1. Глава 1>/ (chapter_dirname, как сейчас)
      001.jpg …       канонический JPEG q95, исходное разрешение
```

Схемы json, ключ главы `"<том>-<номер>"`, правила merge по `updated_at` —
в ТЗ (`spec/reader-cabinet-top100/TZ.md`, раздел «Форматы данных»).

Инварианты:

- `state.json` пишется **только атомарно** (tmp + rename) и только модулем
  `library.rs` — ни UI, ни другие модули напрямую файл не трогают.
- Merge состояний никогда не удаляет записи — только побеждает более
  свежая (`updated_at`) поштучно.
- Тайтл идентифицируется `norm_title` (существующий `normalize_title`);
  привязки к сайтам живут в `manga.json.sources` и только пополняются.
- Старые скачки (раскладка `<тайтл>/<источник>/…` + CBZ) не читаются и не
  трогаются: библиотека строится с нуля, старое остаётся для внешних читалок.

## Новые модули ядра

### `library.rs` — модель библиотеки

Единственная точка доступа к `Library/`:

```rust
pub struct Library { root: PathBuf }           // <корень>/Library
impl Library {
    pub fn scan(&self) -> Vec<LibraryTitle>;             // список тайтлов
    pub fn open(&self, norm_title) -> Option<LibraryTitle>;
    pub fn ensure_title(&self, meta: &MangaMeta) -> LibraryTitle; // создать/дополнить sources
    pub fn read_state(&self, title) -> TitleState;       // с дефолтами
    pub fn write_state(&self, title, patch) -> TitleState; // атомарно, merge внутри
    pub fn merge_states(a, b) -> TitleState;             // чистая функция (тесты)
    pub fn export(&self) -> ExportFile;                  // все manga+state
    pub fn import(&self, file: ExportFile) -> ImportReport; // merge/заглушки
}
```

`LibraryTitle` знает свои главы по скану папок: глава «скачана», если папка
существует и содержит ≥1 страницу. Число страниц = число файлов-картинок.

### `reader.rs` — данные для читалки

Тонкий слой над `library.rs`, без UI-логики:

```rust
pub fn chapter_list(title: &LibraryTitle) -> Vec<ReaderChapter>; // sorted (том, номер)
pub fn chapter_pages(title, chapter_key) -> Vec<PathBuf>;        // NNN.* по алфавиту
pub fn detect_webtoon(pages: &[PathBuf]) -> bool;   // медиана h/w > 2.5 (читает размеры)
```

Картинки в webview грузятся **не через IPC-base64**, а через Tauri asset
protocol (`convertFileSrc`): scope открывается только на корень `Library/`.
Это и быстро (стриминг с диска, кэш webview), и работает одинаково на
Windows и Android (app external files dir — обычная ФС).

### `tracker.rs` — новые главы и автодокачка

```rust
pub async fn check_title(reg, title) -> TrackReport;  // diff (том,номер): сайт − диск
pub async fn check_all(reg, lib, progress_cb) -> Vec<TrackReport>;
```

Цикл: для каждого tracked-тайтла опросить `get_chapters` по всем
`manga.sources`, вычесть скачанные папки, новые главы скачать через
существующий `service.rs` с источника, где новых больше (логика best).
Ошибка сайта → warn в отчёт, обход продолжается. Все запросы через
токен-бакет `http.rs`. Планировщик (запуск при старте + интервал N часов +
«проверить сейчас») живёт в Tauri как одна tokio-задача; ядро планировщика
не содержит — только `check_*` (тестируемо с mock-реестром).

### `top.rs` — сводный топ-100

```rust
pub async fn collect(reg, sources: &[&str], depth) -> Vec<CatalogEntry>; // параллельно, ошибки в warn
pub fn build_top(entries: Vec<CatalogEntry>, m: u32) -> Vec<TopEntry>;   // чистая функция
```

`build_top`: нормализация оценок к 10, группировка записей между сайтами
(`normalize_title` + альт-названия), байесовский балл
`v/(v+m)·R + m/(v+m)·C` (m=1000). Кэш `topcache.json` в app-dir; политика
«показать кэш мгновенно, обновить в фоне если >24ч» — на стороне Tauri/UI.
Клик по записи топа ведёт в существующий флоу тайтла (поиск по названию →
карточка → скачивание) — отдельного пути скачки у топа нет.

## Изменения существующих узлов

| Узел | Изменение |
| --- | --- |
| `source.rs` (god-node) | +DTO `CatalogEntry`; +метод трейта `catalog_top(limit)` с дефолтом `Err(SourceError::NotImplemented)` — существующие 14 адаптеров не трогаются. Единственное изменение контракта. |
| `sources/liblib.rs`, `remanga.rs`, `senkuro.rs` | Реализация `catalog_top` (каталог по рейтингу, ~300 позиций, пагинация). mangadex — опционально (гео-блок). Чистые `parse_catalog` + фикстуры, как у остальных методов. |
| `convert.rs` | Канонический пайплайн: decode (image; AVIF под фичей `avif`) → JPEG q95 → верификация (файл >0, валидный JPEG-заголовок) → удаление оригинала. Не декодировалось → оригинал остаётся как есть (webview покажет), warn. |
| `service.rs` | Пишет в раскладку `Library/<Тайтл>/<Глава>/NNN.jpg`, создаёт/дополняет `manga.json` через `library.rs`. CBZ — только при включённой настройке (деф. выкл). Предохранитель «0 страниц = failed» сохраняется. |
| `storage.rs` | `OutputStorage` дополняется `delete(path)` и `list(dir)` (нужны перекодировке и скану библиотеки; на Android/SAF позже реализуются поверх SAF — интерфейс уже готов). |
| `package.rs` | Без изменений (CBZ-экспорт опционален). |
| `commands.rs` | +IPC: `library_list`, `library_title`, `reader_pages`, `state_get`/`state_patch`, `tracker_check_now`/`tracker_status`, `top_get`/`top_refresh`, `state_export`/`state_import`. Формы закрепляются в `tests/ipc_contract.rs`. |

## Потоки данных (сквозные сценарии)

1. **Скачка**: Поиск → best → `service.rs` → download → convert(JPEG,
   удалить оригинал) → `Library/<Тайтл>/<Глава>/NNN.jpg` + `manga.json`.
2. **Чтение**: Библиотека(UI) → `library.scan` → тайтл → `reader.chapter_list`
   → читалка (asset protocol) → каждое перелистывание → `state_patch`
   (progress; дебаунс ~1с, чтобы не молотить диск).
3. **Продолжить читать**: Кабинет → `state.progress` → читалка на (глава,
   страница).
4. **Трекер**: старт приложения / таймер / кнопка → `tracker.check_all` →
   новые главы → `service.rs` (тот же поток скачки) → бейдж «+N» в Кабинете.
5. **Перенос на другое устройство**: Экспорт → один json → Импорт → merge
   состояний / тайтлы-заглушки → «докачать?» → обычная скачка.
6. **Топ**: открытие страницы → кэш мгновенно → (если >24ч) `top.collect` →
   `build_top` → перерисовка; клик → флоу Тайтла.

## UI (Svelte): новые страницы

- **Библиотека** — сетка обложек локальных тайтлов; карточка тайтла: главы
  (скачанные/прочитанные), закладки, тумблеры «отслеживать»/RTL/зеркало.
- **Читалка** — полноэкранный оверлей: постранично или верт. скролл
  (автовыбор + тумблер), клик по краям/стрелки/свайп, RTL, зеркало,
  предзагрузка ±2, индикатор «стр. i/N», кнопка-закладка.
- **Кабинет** — «читаю сейчас» (прогресс, «Продолжить»), бейджи новых глав,
  закладки, статистика; кнопки экспорт/импорт.
- **Топ-100** — список: место, обложка, сводный балл, оценки по сайтам,
  кнопка обновления и время последнего обновления.
- **Настройки** += интервал трекера, галка CBZ, (существующее — без изменений).

## Тестирование (расширение пирамиды)

- Юнит: `merge_states` (конфликты updated_at), `build_top` (шкалы 5/10,
  малоголосные, слияние сайтов), `detect_webtoon`, ключ главы,
  верификация JPEG.
- Фикстуры: `parse_catalog` новых `catalog_top` — через `record`, как у
  всех адаптеров.
- Wiremock: `tracker.check_all` (новые главы, сбойный сайт не рвёт обход),
  service с новой раскладкой (перекодировка, удаление оригинала, fallback).
- IPC-контракт: формы новых команд.
- QA-панель: +шаг `catalog_top` в per-site прогон.

## Платформенные заметки

- **Android**: читалка/библиотека работают на app external files dir без
  изменений (`FsStorage`). SAF-папка и foreground-service — по-прежнему
  follow-up; интерфейсные крючки (`OutputStorage.delete/list`) уже заложены.
- **Asset protocol scope** — только `Library/` (не весь диск).
- Перекодировка — в `spawn_blocking`-пуле (CPU-bound, не душит IPC).

## Открытые вопросы (решаем по ходу, не блокируют Ф1)

- Точный лимит параллелизма перекодировки на слабых телефонах (стартуем с
  числа ядер/2, замерим).
- mangadex в топе: включаем только если каталог доступен без гео-танцев.
