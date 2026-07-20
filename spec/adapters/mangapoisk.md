# Адаптер источника: MangaPoisk (`mangapoisk`)

Техническая спека для превращения заглушки `mangapoisk` в рабочий адаптер
`MangaSource` в `mangadl/crates/mangadl-core`. Все факты ниже проверены live-
разведкой (curl/WebFetch, 2026-07-20) с сети пользователя. Пункты, помеченные
**[гипотеза]**, проверяются при реализации.

Референсы кода:
- `mangadl/crates/mangadl-core/src/sources/mangahub.rs` — HTML-скрап + чистые `parse_*`.
- `mangadl/crates/mangadl-core/src/sources/remanga.rs` — JSON-паринг, пагинация глав.
- `mangadl/crates/mangadl-core/src/sources/mod.rs` — `base_client` (Cookie/Bearer), `str_or_empty`.
- `mangadl/crates/mangadl-core/src/source.rs` — модели `SearchResult/ChapterInfo/PageInfo`.

---

## 1. Обзор

| Параметр | Значение |
|---|---|
| id | `mangapoisk` |
| name | `MangaPoisk` |
| base_url (реестр) | `https://mangapoisk.live` — **301 → `https://mangapoisk.me`** |
| Канонический хост | `https://mangapoisk.me` (сюда ведёт редирект; сюда же указывают все ссылки) |
| CDN картинок | `https://static2.mangapoisk.me` |
| Движок | **Laravel + Inertia.js (Vue)**. Страницы тайтла/главы — Inertia-компоненты (`Manga/Show`, `Chapter/Show`) с JSON в атрибуте `data-page`. Страница поиска — обычный Blade-HTML (без Inertia). |
| Авторизация | **Не требуется** для search / chapters / pages / картинок — всё отдаётся анонимно (проверено curl без кук). Cookie-сессия из `tokens.json[mangapoisk]` — **опциональна**, нужна лишь для скрытого 18+ контента (`isYaoiHidden`) и, возможно, части закрытых тайтлов. **[гипотеза]** |
| Доступность | Доступен (HTTP 200). Ранее «502 из этой сети» в `docs/SITES.md` — устарело: сайт открылся. Cloudflare-челленджа не замечено (обычный UA проходит). |

**Про редирект и BASE_URL.** `mangapoisk.live` отвечает `301 Moved Permanently`
на `mangapoisk.me`. `base_client` (reqwest) следует редиректам по умолчанию, так
что запросы к `.live` доходят. Но **строить URL результатов** (страница тайтла,
CDN) надо на канонический `.me`, иначе ссылки в UI будут лишний раз редиректить.
Решение: в адаптере завести `BASE_URL = "https://mangapoisk.me"` (адаптер владеет
своими URL, как remanga/mangahub), а `id` в реестре/`token_capture` оставить
`mangapoisk` с хостом `.live` (это лишь идентификатор захвата токена). **Домен
исторически мигрирует** (`.ru/.io/.net/.live/.me`) — держать хост одной константой.

---

## 2. Эндпоинты

### 2.1 Поиск — `GET /search?q={query}` → HTML (Blade, не Inertia)

- Метод/URL: `GET https://mangapoisk.me/search?q=<query>` (латиница и кириллица индексируются; `berserk` → 45 результатов).
- Ответ: обычная HTML-страница каталога. Карточки результатов — ссылки:
  ```html
  <a href="/manga/berserk-of-gluttony" title="Ненасытный Берсерк" class="px-1 py-1">
    <img src="data:image/svg+xml;base64,…"  ... >   <!-- ленивая заглушка -->
  </a>
  ```
- Извлекаемые поля: `href` → `/manga/{slug}` (slug = `manga_id`); `title` атрибут `<a>` → название; обложка — ленивая (в `src` SVG-плейсхолдер, реальный постер в `data-src`/`srcset`, хост `static2…/posters/…`). **[гипотеза]** точный атрибут обложки уточнить на фикстуре; для точного совпадения запроса первый постер иногда уже в `src`.
- `data-page` на странице поиска **нет** — парсить как HTML (селектор `a[href^="/manga/"]`, как `mangahub::parse_search`).
- **[гипотеза]** возможен JSON-autocomplete (в HTML встречается слово `autocomplete`); `/api/search` возвращает 404 — публичного JSON-search нет. Оставляем HTML-скрап.

### 2.2 Главы — `GET /manga/{slug}?tab=chapters&page={N}` → HTML с Inertia `data-page`

- Метод/URL: `GET https://mangapoisk.me/manga/{slug}?tab=chapters&page=<N>` (N с 1).
- Обычный запрос (без спец-заголовков) возвращает полный HTML, где в атрибуте
  `data-page="{…}"` лежит JSON Inertia (HTML-escape: `&quot;`→`"`, `&amp;`→`&`,
  `&#39;`→`'`). Проверено: `?page=3` отдаёт `current_page:3` — **пагинация работает
  простым query-параметром, заголовки Inertia не нужны.**
- Форма (после декодирования сущностей и `serde_json`):
  ```jsonc
  { "component": "Manga/Show",
    "props": {
      "manga": { "title": "...", "chapters_count": 208,
                 "poster": { "link": "https://static2…/posters/3125/….jpg",
                             "link_mini": "…_mini.jpg" },
                 "firstChapter": {...}, "lastChapter": {...},
                 /* alt-названия: [гипотеза] поле вида "alt_title"/"other_names" — уточнить */ },
      "chapters": {
        "data": [
          { "id": 1089912,
            "link": "/manga/clinic-of-horrors-abs3kCJ/chapter/2-119",
            "name": "Риск Заражения",
            "volume": "2", "number": "119",
            "extra": false, "title": "119 Риск Заражения Том 2",
            "read": false, "finished": null, "last_page_number": null },
          ...
        ],
        "meta": { "current_page": 1, "last_page": 5, "per_page": 50, "total": 208 }
      }
    },
    "version": "5dde9413a55fc23af91963c7440cf05c" }
  ```
- Пагинация: `per_page = 50`. Цикл `page = 1..=meta.last_page`, склеиваем
  `props.chapters.data`. (208 глав → 5 страниц.) Как `remanga` крутит `titles/chapters`.
- **Альтернатива [гипотеза, не нужна]:** Inertia partial-reload —
  `GET …?tab=chapters&page=N` c заголовками `X-Inertia: true`,
  `X-Inertia-Version: <version>`, `X-Inertia-Partial-Data: chapters`,
  `X-Inertia-Partial-Component: Manga/Show` → `application/json` тот же `props`.
  Требует совпадения версии (иначе `409` + `X-Inertia-Location`). Версия меняется
  на каждом деплое → **предпочитаем простой HTML+query-путь** (иммунен к версии).

### 2.3 Страницы главы — `GET /manga/{slug}/chapter/{volume}-{number}` → HTML с Inertia `data-page`

- Метод/URL: `GET https://mangapoisk.me/manga/{slug}/chapter/{volume}-{number}`
  (напр. `/chapter/2-119` = том 2, глава 119). Сегмент `{volume}-{number}` берётся
  прямо из поля `chapters.data[].link` (или собирается из `volume`/`number`).
- В `data-page` компонент `Chapter/Show`, ключ `props.pages`:
  ```jsonc
  "pages": [
    { "id": 25461355,
      "link": "https://static2.mangapoisk.me/pages/3125/1089912/xsJmyb8l….jpg",
      "width": 800, "height": 1277, "number": 1 },
    ...
  ]
  ```
- `link` — **абсолютный** URL картинки (готов к скачиванию мультисорс-путём
  `sources/download`). `number` — индекс страницы с 1.

---

## 3. Маппинг в модели

### SearchResult (из HTML поиска)
| Поле | Источник |
|---|---|
| `source_id` | `"mangapoisk"` |
| `manga_id` | slug из `href="/manga/{slug}"` |
| `title` | атрибут `title` у `<a>` (fallback — текст ссылки) |
| `alt_titles` | — (в карточке поиска нет; пусто) |
| `url` | `https://mangapoisk.me/manga/{slug}` |
| `cover` | `data-src`/`srcset` карточки (постер `static2…`), если реальный URL; иначе `""` **[гипотеза по атрибуту]** |
| `chapters_count` | `None` в поиске (счётчик берём из `get_chapters`; агрегатор всё равно считает уникальные) |

### ChapterInfo (из `props.chapters.data[]`)
| Поле | Источник |
|---|---|
| `chapter_id` | сегмент URL `"{volume}-{number}"` (из `link` или из `volume`+`number`) — именно он нужен `get_pages` |
| `volume` | `volume` (строка) |
| `number` | `number` (строка) |
| `name` | `name` |
| `team` | `""` — сайт **не** различает команды перевода (единый склеенный список глав) |
| `branch_id` | `None` — веток нет |

**Ветки / уникальные главы.** MangaPoisk отдаёт один плоский список глав на тайтл
(без `branch_id`, без разбивки по командам). Поэтому `branch_id = None`, `team = ""`.
«Актуальность» для агрегатора = число уникальных `(volume, number)` —
`aggregator._unique_chapter_count` работает без изменений.

### PageInfo (из `props.pages[]`)
| Поле | Источник |
|---|---|
| `index` | `number` |
| `url` | `link` (абсолютный `static2…`) |
| `headers` | `Referer: https://mangapoisk.me/` (см. §4) |

---

## 4. Заголовки и картинки

- Хост картинок: `https://static2.mangapoisk.me/pages/{mangaId}/{chapterId}/{hash}.(jpg|png|webp)`.
- **[гипотеза]** `Referer` для CDN, вероятно, **не обязателен** (curl тянул картинки
  без него), но ставим `Referer: https://mangapoisk.me/` защитно — как в
  `mangahub`/`remanga`. Хотлинк-защиты не замечено.
- User-Agent — общий `config::USER_AGENT` (через `base_client`).
- Токен (если задан) идёт как `Cookie: …` заголовком — `base_client` уже умеет
  различать `Cookie: `-префикс и Bearer. Для mangapoisk формат захвата — Cookie-сессия.

---

## 5. Риски

1. **HTML-entity decode перед JSON.** `data-page` экранирован (`&quot;` и др.).
   Обязателен корректный HTML-unescape значения атрибута до `serde_json`
   (мин. `&quot; &amp; &#39; &lt; &gt;`; надёжнее — библиотечный декодер). Ошибка
   здесь = невалидный JSON. Средний риск, покрывается юнит-тестом.
2. **Пагинация глав (per_page=50).** Без цикла до `meta.last_page` длинные тайтлы
   обрежутся до 50 глав. Высокий риск функциональной неполноты — обязателен цикл.
3. **Inertia-версия.** Актуальна только для JSON partial-reload пути (его не берём).
   Простой HTML+`?page=` от версии не зависит.
4. **Тайтлы, снятые правообладателем.** У части тайтлов главы удалены (напр.
   `berserk` показывает «Главы удалены по требованию правообладателя»,
   `chapters.data` пуст / есть флаг `abuse`). Адаптер должен вернуть 0 глав без паники.
5. **18+ / `isYaoiHidden`.** Часть контента может скрываться без Cookie-сессии.
   Опциональный токен `mangapoisk` (Cookie) снимает ограничение. **[гипотеза]**
6. **Смена вёрстки/домена.** Домен исторически мигрирует; хост — одна константа.
   `data-page` — стабильный контракт Inertia, устойчивее CSS-скрапа, но JS-редизайн
   возможен. Низкий/средний риск.
7. **Антибот.** Сейчас нет; Laravel-сайты иногда включают Cloudflare — на будущее
   учесть в `http`/ретраях (429/5xx уже обрабатываются `RetryPolicy`).
8. **Ленивые обложки в поиске.** Реальный URL постера может быть в `data-src`, а не
   `src` — обложка не критична (косметика), при неудаче оставляем `""`.

---

## 6. Критерии приёмки

- **Live smoke (CLI):** `cargo run -p mangadl-cli -- test-source mangapoisk "<query>"`
  проходит цепочку search → get_chapters → get_pages → скачивание 1–3 страниц.
  - Для live-теста брать тайтл с живыми главами (напр. запрос по «клиник»/
    «clinic of horrors», slug `clinic-of-horrors-abs3kCJ`). **Внимание:** `berserk`
    на этом сайте снят правообладателем — не годится как позитивный кейс скачивания.
  - Ожидаемо: `search` возвращает ≥1 результат; `get_chapters` — все 208 глав
    (5 страниц по 50); `get_pages` для `2-119` — 23 страницы с абсолютными
    `static2…` URL; скачивание страницы отдаёт валидный JPEG.
- **Статус источника** в реестре меняется `stub` → `verified` (или `unverified`
  до live-подтверждения), исчезает из `stubs.rs`.
- **Юнит-тесты на фикстурах (офлайн, PR-гейт `cargo test`):**
  - `parse_search`: из HTML поиска извлекает slug + title (+ обложку, если есть),
    дедуп по slug, отбрасывает не-`/manga/` ссылки. Порт логики `mangahub`.
  - `decode_data_page` + `parse_chapters_page`: из `data-page`-HTML достаёт
    `props.chapters.data` (id/link/volume/number/name) и `meta.last_page`;
    `chapter_id == "{volume}-{number}"`; пустой `data` (снятый тайтл) → `[]`.
  - `parse_pages`: из `Chapter/Show` `data-page` даёт `PageInfo` с `index=number`,
    абсолютным `url`, `Referer`-заголовком; порядок по `number`.
  - Крайние случаи: HTML-сущности, `volume`=`""`, дробный `number` (`699.5`),
    отсутствие `meta` (единственная страница).
- Один сбойный запрос по источнику не роняет агрегатор (ошибки ловятся, как в others).

---

## 7. План реализации

1. **Фикстуры** (через `cargo run -p mangadl-cli -- record …` или curl, положить в
   `mangadl/crates/mangadl-core/tests/fixtures/mangapoisk/`):
   - `search.html` ← `GET /search?q=berserk`
   - `manga_show_p1.html` ← `GET /manga/clinic-of-horrors-abs3kCJ?tab=chapters&page=1`
     (и опц. `…p2.html` для проверки пагинации/meta)
   - `chapter_show.html` ← `GET /manga/clinic-of-horrors-abs3kCJ/chapter/2-119`
2. **`sources/mangapoisk.rs`** (по образцу `remanga.rs` + `mangahub.rs`):
   - Константы `ID/NAME/BASE_URL="https://mangapoisk.me"/IMG_CDN`.
   - Хелпер `decode_data_page(html) -> Result<serde_json::Value>`: найти атрибут
     `data-page="…"` (через `scraper` селектор `#app[data-page]` или `[data-page]`),
     HTML-unescape значение, `serde_json::from_str`. Переиспользовать `str_or_empty`,
     `py_str` из `mod.rs`.
   - `parse_search(html, limit) -> Vec<SearchResult>` — `scraper`, `a[href^="/manga/"]`,
     дедуп по slug, `title`-атрибут (как `mangahub::parse_search`).
   - `parse_chapters_page(value) -> (Vec<ChapterInfo>, last_page)` — из `props.chapters`.
   - `parse_pages(value) -> Vec<PageInfo>` — из `props.pages`.
   - Структура `MangaPoiskSource { client, policy }`, `new(token)` →
     `base_client(config::USER_AGENT, token)` (Cookie-сессия поддержана автоматически).
   - `get_text(url, query)` — как в `mangahub` (`http::request_with_retries` + `record::tap`).
   - `impl MangaSource`:
     - `search`: `GET {BASE_URL}/search?q={query}` → `parse_search`.
     - `get_chapters`: цикл `page=1..=last_page` по `…/manga/{id}?tab=chapters&page=N`,
       на каждой итерации `decode_data_page` → `parse_chapters_page`, склейка.
     - `get_pages`: `GET {BASE_URL}/manga/{manga_id}/chapter/{chapter.chapter_id}` →
       `decode_data_page` → `parse_pages`.
     - `id/name/base_url`, `status()` → `Verified`/`Unverified`.
3. **Реестр/заглушки:**
   - `sources/mod.rs`: `pub mod mangapoisk;`.
   - `registry.rs`: добавить конструктор `mangapoisk` (с токеном), убрать из
     `stubs.rs` `STUBS` (уменьшить массив `[StubMeta; 7]` → 6) и из порядка Python-паритета.
   - Обновить `docs/SITES.md` (доступен, verified) и `PROGRESS.md`.
4. **Тесты** (`#[cfg(test)] mod tests` в `mangapoisk.rs`) — на строковых/файловых
   фикстурах, без сети (см. §6). Прогон `cargo test --workspace`.
5. **Переиспользование:** `base_client` (Cookie/Bearer), `http::request_with_retries`
   + `RetryPolicy`, `record::tap`, `str_or_empty`/`py_str`, `scraper`, `serde_json` —
   всё уже в крейте; новых зависимостей не требуется (HTML-unescape: у `scraper`
   `.attr()` уже отдаёт декодированное значение атрибута — отдельный декодер, скорее
   всего, **не нужен**, проверить на фикстуре; иначе — крейт `html-escape`). **[гипотеза]**
