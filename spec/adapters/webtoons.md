# Адаптер источника: WEBTOON (`webtoons`)

Техническая спека для превращения заглушки `webtoons` (`stubs.rs`) в рабочий
адаптер `MangaSource`. Референсы структуры адаптера: `sources/mangahub.rs`
(HTML-скрап), `sources/remanga.rs` (структура + `parse_*` на фикстурах),
`sources/mod.rs` (`base_client`, helpers), `source.rs` (модели).

Легенда: ✅ проверено живой разведкой (WebFetch/WebSearch, 2026-07-20);
🔶 гипотеза (обосновано сторонними загрузчиками, но не подтверждено на сырой
HTML в этой сессии — валидировать при реализации на фикстуре).

---

## 1. Обзор

| Параметр | Значение |
|---|---|
| `id` | `webtoons` |
| `name` | `WEBTOON` |
| `base_url` | `https://www.webtoons.com` |
| Тип | Глобальный вебкомикс-портал, **HTML-скрапинг** (публичного JSON-API нет) |
| Домен сайта | `www.webtoons.com` (мобильный дублёр — `m.webtoons.com`) |
| CDN картинок | `webtoon-phinf.pstatic.net` (Naver/pstatic); превью-обложки — тот же хост ✅ |
| Доступность | ✅ Из этой сети доступен; поиск, список эпизодов и вьюер отдаются HTML |
| Авторизация | Cookie-сессия (ключ `webtoons` в `tokens.json`). Контент **публичный**; логин нужен только для 18+/mature-тайтлов 🔶 |
| Ветки перевода | ❌ Нет. Один тайтл = один поток эпизодов (в отличие от remanga) |
| Локали | Путь несёт локаль: `/en/…`. Официальные локали: en, es, fr, de, th, id, zh-hant. **Русской локали у webtoons.com нет** — рабочая локаль `en` 🔶 (ТЗ упоминало ru — это неверная гипотеза; фиксируем `en`) |

**Статус токена.** Формат в `tokens.json` — строка `Cookie: <куки>`; `base_client`
(`mod.rs`) уже умеет её распознавать по префиксу `Cookie: ` и слать заголовком
`Cookie`, а не `Authorization`. Токен опционален: search/список/страницы обычного
тайтла работают анонимно; для mature — обязателен (иначе редирект на age-gate) 🔶.

---

## 2. Эндпоинты

Все три шага — GET HTML-страниц. Никаких JSON-ответов. Разбор через `scraper`
(как в `mangahub.rs`), чистые `parse_*(html) -> …` тестируются на фикстурах.

### 2.1 Поиск — `search(query, limit)` ✅

```
GET https://www.webtoons.com/en/search?keyword=<query>
```

- Параметр: `keyword` (URL-энкод пробелов). 🔶 Есть также `searchType=ALL|WEBTOON|CHALLENGE`.
- Ответ — HTML со списком карточек, разбит на секции **ORIGINALS** и **CANVAS**
  (Canvas = пользовательский контент; в один запрос попадают обе).
- Ссылка карточки (это и есть идентификатор тайтла): ✅

  ```
  /en/<genre>/<slug>/list?title_no=<title_no>
  ```
  Реальные примеры из живой выдачи по «true beauty»:
  - `/en/romance/truebeauty/list?title_no=1436`
  - `/en/canvas/summer-boo/list?title_no=645685`
  - `/en/canvas/true-colors/list?title_no=397241`

- В карточке: обложка (`webtoon-phinf.pstatic.net/...`), название, автор,
  агрегат просмотров («1B Views», «75M Views»). **Счётчика глав в выдаче нет** ✅
  → `chapters_count = None` на этапе поиска.
- Селекторы 🔶 (валидировать на фикстуре): ссылки ловим по
  `a[href*="/list?title_no="]`; из href достаём `genre`, `slug`, `title_no`;
  название — текст `.subj` внутри карточки (fallback: `img[alt]` или сам slug).
  Каждый `title_no` берём один раз (дедуп как `seen` в `mangahub.rs`).

### 2.2 Список эпизодов — `get_chapters(manga_id)` ✅ (URL) / 🔶 (селекторы)

```
GET https://www.webtoons.com/en/<genre>/<slug>/list?title_no=<title_no>&page=<N>
```

- Ссылка эпизода: ✅

  ```
  /en/<genre>/<slug>/<episode-slug>/viewer?title_no=<title_no>&episode_no=<M>
  ```
  Пример: `/en/romance/truebeauty/episode-7/viewer?title_no=1436&episode_no=8`.

- Селекторы 🔶: контейнер списка `ul#_listUl`; элементы `ul#_listUl > li`;
  внутри — `a[href*="/viewer?"]`, заголовок эпизода `.subj`, номер-бейдж `.tx`
  (текст вида `#8`), дата `.date`. `episode_no` надёжнее брать из query-параметра
  href, а не из бейджа.
- Порядок на странице — свежие сверху; как в `mangahub.rs`, разворачиваем в
  возрастание (`reverse()`), чтобы качать с первого эпизода.
- **Пагинация эпизодов** 🔶 (ключевой риск): список отдаётся страницами (~10
  эпизодов), внизу блок `.paginate` со ссылками `a[href*="&page="]`; после 10-й
  страницы — кнопка «следующая десятка» `a.pg_next`. Алгоритм: идём по `page=1,2,…`,
  пока страница возвращает новые `episode_no` (или пока `.pg_next`/следующая
  ссылка существует), дедуп по `episode_no`. Аналог постраничного цикла в
  `remanga.rs::get_chapters`, но признак конца — «страница не дала новых эпизодов».

### 2.3 Страницы эпизода — `get_pages(manga_id, chapter)` ✅ (img/Referer) / 🔶 (контейнер)

```
GET https://www.webtoons.com/en/<genre>/<slug>/<episode-slug>/viewer?title_no=<title_no>&episode_no=<M>
```

- Картинки полос комикса лежат в контейнере `div#_imageList`; сами элементы —
  `img._images`, **реальный URL в атрибуте `data-url`** (ленивая загрузка;
  `src` — это заглушка-плейсхолдер `webtoons-static.pstatic.net/.../bg_transparency.png`,
  её брать нельзя). ✅ (`img._images` + `data-url` подтверждены; id `#_imageList` — 🔶)
- URL картинок — абсолютные, хост `webtoon-phinf.pstatic.net`. Нумерация с 1 в
  порядке появления в DOM (сверху вниз = порядок чтения).
- Селектор 🔶: `#_imageList img._images` (fallback: `img[data-url]`); фильтр — как
  в `mangahub.rs::parse_pages`, только по `data-url`, оставляя `.jpg/.jpeg/.png/.webp`.

---

## 3. Маппинг в модели (`source.rs`)

### SearchResult
| Поле | Источник |
|---|---|
| `source_id` | `"webtoons"` |
| `manga_id` | `"<genre>/<slug>/<title_no>"` — самодостаточная строка для реконструкции URL списка (см. ниже) |
| `title` | текст `.subj` карточки |
| `alt_titles` | `[]` (в выдаче нет) |
| `url` | `https://www.webtoons.com/en/<genre>/<slug>/list?title_no=<title_no>` |
| `cover` | абсолютный `webtoon-phinf.pstatic.net/...` из `img` карточки |
| `chapters_count` | `None` (в поиске не отдаётся) |
| `extra` | 🔶 можно положить `{"title_no": …, "genre": …, "slug": …}` для отладки |

**Дизайн `manga_id`.** `get_chapters` получает только строку `manga_id`, а URL
списка требует `genre` + `slug` + `title_no`. Поэтому кодируем всё в `manga_id`:
`"<genre>/<slug>/<title_no>"` и парсим обратно в адаптере. (Запасной вариант:
`title_no` + плейсхолдерный genre — сервер 301-редиректит на канонический путь по
`title_no`, а reqwest следует редиректам; но явное хранение genre/slug надёжнее и
не зависит от редирект-поведения.)

### ChapterInfo
| Поле | Источник |
|---|---|
| `chapter_id` | относительный путь вьюера `en/<genre>/<slug>/<episode-slug>/viewer?title_no=<title_no>&episode_no=<M>` — самодостаточно для `get_pages` без повторного знания slug |
| `volume` | `""` (у webtoons нет томов) |
| `number` | `episode_no` (`M`) как строка |
| `name` | заголовок эпизода (`.subj`) |
| `team` | `""` (нет команд перевода) |
| `branch_id` | `None` (нет веток) |

«Уникальные главы» для агрегатора (`_unique_chapter_count`) = число эпизодов по
`(volume="", number=episode_no)` — то есть просто число эпизодов. Это корректно:
webtoons не дублирует эпизоды ветками.

### PageInfo
| Поле | Источник |
|---|---|
| `index` | порядковый с 1 |
| `url` | `data-url` (абсолютный, `webtoon-phinf.pstatic.net`) |
| `headers` | **`{"Referer": "https://www.webtoons.com"}`** — обязательно (см. §4) |

---

## 4. Заголовки и картинки (критично)

Хост `webtoon-phinf.pstatic.net` отдаёт **403** на запрос картинки без корректного
`Referer` на домен webtoons. ✅ (подтверждено и разведкой, и всеми сторонними
загрузчиками). Поэтому:

- В каждый `PageInfo.headers` кладём `Referer: https://www.webtoons.com`
  (со слэшем `https://www.webtoons.com/` тоже работает — оба варианта валидны).
  Механика 1:1 как `referer_headers()` в `mangahub.rs`/`remanga.rs`, только значение —
  домен webtoons, а не `base_url` CDN.
- Скачиватель мультисорса (`sources/download.rs` / `http`) уже умеет применять
  `PageInfo.headers` при GET картинки — новый код в загрузчике не нужен, вся
  специфика инкапсулирована в адаптере.
- Построение URL: **не строим сами** — берём готовый абсолютный `data-url` как есть.
  Никаких относительных путей и шаблонов (в отличие от remanga cover).
- 🔶 User-Agent: `config::USER_AGENT` из `base_client` обычно достаточно; если CDN
  начнёт резать — добавить UA десктопного браузера в per-request headers.

---

## 5. Риски

| Риск | Влияние | Митигия |
|---|---|---|
| **Пагинация эпизодов** 🔶 | Длинные тайтлы (сотни эпизодов) отдаются десятками страниц; наивный разбор одной страницы → неполный список | Цикл по `page=N` до «нет новых episode_no»; фикстуры на 1 стр. и на границе десятки |
| **Антибот / Cloudflare** | Поиск/список могут отвечать челленджем или пустым HTML | Ретраи (`http::RetryPolicy`); UA десктопа; при пустом `#_listUl` — понятная `SourceError::Parse`, а не паника |
| **Ленивая загрузка `src` vs `data-url`** ✅ | Взять `src` → скачаешь прозрачный плейсхолдер | Читать только `data-url`; юнит-тест, что плейсхолдер `bg_transparency.png` отфильтрован |
| **Motiontoon / JS-рендер** 🔶 | Часть тайтлов (интерактивные) грузит кадры через JS, `#_imageList` пустой | Детектить пустой список картинок → `SourceError` с пометкой «JS-рендер, не поддержан»; не ронять поиск |
| **Локали / ru** 🔶 | Русской локали нет; жёстко `en` | Зафиксировать `en` в путях; ТЗ-упоминание ru считать ошибочным |
| **18+ за логином** 🔶 | Mature-тайтл без cookie → age-gate вместо контента | Токен `webtoons` (Cookie); при редиректе на age-gate — внятная ошибка |
| **Хрупкость селекторов** ✅ (общая для скрапинга) | Смена вёрстки ломает `parse_*` (как случилось с mangahub) | `parse_*` изолированы и покрыты фикстурами; при 0 результатов — не тихий провал |
| **Смена CDN-хоста** | pstatic может добавить новые поддомены | Фильтровать по расширению картинки, а не по хардкоду хоста |

---

## 6. Критерии приёмки

1. `cargo run -p mangadl-cli -- test-source webtoons "true beauty"` проходит
   полный pipeline: search → выбор тайтла → get_chapters → get_pages первого
   эпизода → все `PageInfo.url` абсолютны и несут `Referer` в `headers`.
2. `doctor` / `test-all` показывают `webtoons` как `verified` (не `stub`).
3. Юнит-тесты на фикстурах (сырой HTML в тесте, как в `mangahub.rs`):
   - `parse_search` — из карточки достаёт `title_no`, `genre`, `slug`, `title`,
     `cover`; дедуп по `title_no`; секции ORIGINALS+CANVAS обе попадают.
   - `parse_chapters` — из `#_listUl` достаёт `episode_no` и заголовок; порядок
     по возрастанию; пагинация склеивается без дублей.
   - `parse_pages` — из `#_imageList` берёт только `data-url` картинок,
     отбрасывает плейсхолдер `bg_transparency.png`; `index` с 1; каждый
     `PageInfo.headers["Referer"] == "https://www.webtoons.com"`.
4. `cargo fmt` + `cargo clippy -- -D warnings` чисто; `cargo test --workspace`
   (офлайн-гейт) зелёный.
5. Один сбойный webtoons-запрос не роняет агрегатный поиск (ошибка ловится по
   источнику) — как для остальных адаптеров.

---

## 7. План реализации

**Файлы**
- `mangadl/crates/mangadl-core/src/sources/webtoons.rs` — новый адаптер
  (`WebtoonsSource` + `parse_search`/`parse_chapters`/`parse_pages` + `#[cfg(test)]`).
- `sources/mod.rs` — `pub mod webtoons;`.
- `sources/stubs.rs` — удалить `webtoons` из массива `STUBS` (стало **6** заглушек);
  поправить размер `[StubMeta; N]` и тест индексов.
- `registry.rs` — зарегистрировать `WebtoonsSource::new(token)` (по образцу
  `MangaHubSource`); токен тянуть из `tokens.json` по ключу `webtoons`.
- (опц.) фикстуры HTML в `tests/fixtures/webtoons/` или инлайном в юнит-тестах
  (как `mangahub.rs` — инлайн-строки; проще и в стиле проекта).

**Шаги**
1. Скелет по образцу `mangahub.rs`: `client`/`policy`, `get_text`, реализация
   трейта; `status()` по умолчанию `Verified`.
2. `parse_search` + юнит-тест на фикстуре из реальной выдачи (карточка ORIGINALS +
   карточка CANVAS). Свериться с §2.1.
3. `parse_chapters` (одна страница) + `get_chapters` с циклом пагинации; юнит-тест
   на одностраничном и «границном» HTML.
4. `parse_pages` (`#_imageList img._images[data-url]`, фильтр плейсхолдера,
   Referer в headers) + юнит-тест.
5. Снять заглушку, зарегистрировать в реестре, поправить счётчик STUBS и тесты.
6. Live-прогон `test-source webtoons "true beauty"`; при расхождении селекторов
   (🔶) — подстроить по реальному HTML и обновить фикстуры.
7. `cargo fmt`/`clippy`/`test --workspace`; обновить `PROGRESS.md`/`SITES.md` и
   MEMORY (реестр: 12 адаптеров + 6 заглушек).

**Порядок хранения id (напоминание для реализации).**
`manga_id = "<genre>/<slug>/<title_no>"`, `chapter_id =` относительный путь вьюера
с `episode_no` — оба самодостаточны, повторные HTTP-запросы для «дособрать URL» не
нужны.
```

---

## Вердикт

🟢 Адаптер реализуем скрапингом, риск умеренный. Три живых эндпоинта HTML
подтверждены разведкой: поиск `/en/search?keyword=` → карточки с
`/…/list?title_no=<id>`; список — тот же путь + `&page=N` со ссылками
`/…/viewer?title_no=<id>&episode_no=<M>`; вьюер — картинки в `img._images`,
реальный URL в `data-url` на `webtoon-phinf.pstatic.net`. Обязателен
`Referer: https://www.webtoons.com` в `PageInfo.headers`, иначе CDN отдаёт 403
(подтверждено). Главные незакрытые места (помечены 🔶): точные CSS-классы списка
эпизодов и механика пагинации длинных тайтлов, JS-рендер motiontoon-тайтлов и
age-gate для 18+ — их валидируют на фикстуре/live при кодинге; русской локали у
webtoons нет, фиксируем `en`.
