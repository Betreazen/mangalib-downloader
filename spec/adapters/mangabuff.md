# Адаптер источника: MangaBuff

- **id:** `mangabuff`
- **name:** MangaBuff
- **base_url:** `https://mangabuff.ru`
- **Текущий статус:** заглушка (`sources/stubs.rs`), реестр `registry.rs:184`, захват токена `token_capture.rs:30`.
- **Цель:** превратить заглушку в рабочий адаптер `MangaSource` (search / get_chapters / get_pages).
- **Референсы шаблона:** `sources/mangahub.rs` (HTML-скрап через `scraper`), `sources/remanga.rs` (структура parse_*), `sources/mod.rs::base_client` (Cookie/Bearer), `source.rs` (модели).

> Легенда: **[проверено]** — подтверждено живыми запросами `curl`/WebFetch к сайту 2026-07-20;
> **[гипотеза]** — предположение, требует проверки при реализации.

---

## 1. Обзор

- **Движок:** серверный PHP-рендер (по ТЗ — Laravel; в разметке фреймворк не выдаёт себя, вёрстка кастомная, БЭМ-классы `cards__*`, `chapters__*`, `manga__*`, `reader*`). Футер: «весь контент взят из свободных источников». **[проверено]**
- **Домен сайта:** `https://mangabuff.ru`. **[проверено]**
- **CDN картинок:** `https://c<N>.mangabuff.ru/chapters/...` (наблюдался `c3`; префикс `c1/c2/c3` — набор зеркал, на странице читалки есть переключатель серверов `reader-chapters__server`). **[проверено для c3; c1/c2 — гипотеза о зеркалах]**
- **Ключевое отличие от MangaHub:** весь контент — включая полный список URL страниц главы — **отдаётся в серверном HTML**. JS/AJAX для получения данных не нужен. Проблема MangaHub (список глав/страниц ушёл в JS → 0 глав) здесь **не воспроизводится**. **[проверено]**
- **Авторизация:** Cookie-сессия. Токен в `tokens.json` ключ `mangabuff` = строка вида `Cookie: PHPSESSID=…; REMEMBERME=…`. `base_client` (`mod.rs:47`) при префиксе `Cookie: ` шлёт её заголовком `Cookie`, а не `Authorization`. **[проверено: механизм в base_client]**
- **Нужна ли авторизация для чтения:** search / title / reader вернули HTTP 200 **без** cookie (плейн `curl`). Значит для публичного контента токен не обязателен. Контент 18+, вероятно, скрыт за логином — тогда пригодится Cookie. **[проверено: 200 без cookie; 18+-гейт — гипотеза]**

---

## 2. Эндпоинты

Все три — **обычные HTML-страницы** (GET), парсим `scraper`-ом как в `mangahub.rs`. JSON API не обнаружено. **[проверено]**

### 2.1 Поиск

```
GET https://mangabuff.ru/search?q=<query>
```

- Возвращает **полную HTML-страницу** сайта с блоком результатов. **[проверено]**
- Контейнер результатов: `<div class="cards cards--full-page">`.
- Карточка тайтла:
  ```html
  <a href="https://mangabuff.ru/manga/nenasytnyi-berserk" class="cards__item" data-id="24385">
      <div class="cards__img" style="background-image: url('/x180/img/manga/posters/nenasytnyi-berserk.jpg?1')"></div>
      <span class="cards__rating cards__rating--green">8.0</span>
      <div class="cards__name">Ненасытный Берсерк</div>
      <div class="cards__info">Манга, Экшен</div>
  </a>
  ```
- **Дискриминатор:** селектор `a.cards__item` (не просто `a[href*="/manga/"]` — в шапке/меню есть ссылки `/manga/top` и т.п.). **[проверено]**
- Slug тайтла = последний сегмент href: `/manga/<slug>`. **[проверено]**

### 2.2 Список глав (страница тайтла)

```
GET https://mangabuff.ru/manga/<slug>
```

- Полный список глав — в серверном HTML. **[проверено]**
- Элемент главы:
  ```html
  <a href="https://mangabuff.ru/manga/radi-belosnezhki/1/104"
     class="chapters__item" data-chapter="104" data-chapter-date="20.07.2026">
      <div class="chapters__volume">Том <span>1</span></div>
      <div class="chapters__value">Глава <span>104</span></div>
      <div class="chapters__name"></div>
      <div class="chapters__add-date">20.07.2026</div>
      <button class="favourite-send-btn chapters__like-btn" data-id="538816" data-type="mangaChapter">…</button>
  </a>
  ```
- **URL главы** = `/manga/<slug>/<volume>/<number>` (том и номер прямо в пути). **[проверено]**
- **Внутренний id главы** (`mangaChapter`) = `data-id` на кнопке лайка (`538816`). Для скачивания **не нужен** — читалка адресуется путём `<vol>/<num>`. **[проверено]**
- **Дубли:** список глав присутствует в HTML дважды — в сайдбаре «горячих» (`a.hot-chapters__item`) и в основном списке (`a.chapters__item`). Парсим только `a.chapters__item` и дедупим по `(volume, number)`. **[проверено]**
- **Пагинация:** у тайтла на 104 главы всё в одной странице, признаков подгрузки/пагинации нет. Для очень длинных тайтлов (1000+) поведение не проверено. **[гипотеза: одностраничный список]**
- **Метаданные тайтла** (для обложки/alt): `<meta property="og:image" content="https://mangabuff.ru/img/manga/posters/<slug>.jpg?1">`, `<meta property="og:title" content="Ради Белоснежки / For snow white - …">` (альт-названия через ` / `). **[проверено]**

### 2.3 Страницы главы (читалка)

```
GET https://mangabuff.ru/manga/<slug>/<volume>/<number>
```

- Все картинки — **в серверном HTML**, внутри `<div class="reader">`. **[проверено]**
- Первые ~3 страницы — в `src` (eager), остальные — в `data-src` (lazy). Парсим **оба** атрибута. **[проверено]**
  ```html
  <img src="https://c3.mangabuff.ru/chapters/baegseol-eul-wihayeo/1/104/1-fBeWhGXlvzMNZ1uXrIGz.jpeg?1784544719">
  ...
  <img data-src="https://c3.mangabuff.ru/chapters/baegseol-eul-wihayeo/1/104/4-DaEe9G5S2K1PCSqswdEz.jpeg?1784544719">
  ```
- Формат URL: `https://c<N>.mangabuff.ru/chapters/<cdn-slug>/<vol>/<num>/<page>-<hash>.jpeg?<timestamp>`. **[проверено]**
- **КРИТИЧНО:** `<cdn-slug>` в URL картинки **не совпадает** со slug сайта. Сайт: `radi-belosnezhki`; CDN: `baegseol-eul-wihayeo` (оригинальная корейская романизация). Значит URL картинок **невозможно сконструировать** из slug — их обязательно извлекать из HTML читалки. **[проверено]**
- AJAX/JSON-эндпоинта со списком страниц искать не нужно — его роль выполняет серверный HTML. **[проверено]**

---

## 3. Маппинг в модели

### SearchResult (`source.rs`)
| Поле | Источник | Примечание |
|------|----------|------------|
| `source_id` | `"mangabuff"` | |
| `manga_id` | slug из href `a.cards__item` | последний сегмент `/manga/<slug>` |
| `title` | текст `.cards__name` | **[проверено]** |
| `alt_titles` | — | в карточке поиска нет; альт-названия есть только на странице тайтла (`og:title` через ` / `). Оставить `[]`. **[гипотеза]** |
| `url` | `https://mangabuff.ru/manga/<slug>` | |
| `cover` | `https://mangabuff.ru/img/manga/posters/<slug>.jpg` | в карточке — только превью `/x180/img/manga/posters/<slug>.jpg`; полноразмер по паттерну `og:image`. Можно взять превью как есть. **[проверено паттерн]** |
| `chapters_count` | `None` | карточка поиска число глав не отдаёт. **[проверено: отсутствует]** |
| `extra` | опц. рейтинг/тип (`.cards__rating`, `.cards__info`) | необязательно |

### ChapterInfo
| Поле | Источник | Примечание |
|------|----------|------------|
| `chapter_id` | `"<vol>/<num>"` из href | напрямую адресует читалку в get_pages. **[проверено]** |
| `volume` | `<vol>` из href (или `.chapters__volume span`) | href надёжнее |
| `number` | `<num>` из href (сверка с `data-chapter`) | |
| `name` | текст `.chapters__name` | часто пусто. **[проверено]** |
| `team` | `""` | сайт — единый релиз, команд перевода не показывает. **[проверено: нет команд]** |
| `branch_id` | `None` | **веток перевода нет** — одна каноническая линия глав. **[проверено]** |

- **Уникальные главы:** по `(volume, number)` (как в агрегаторе). Дедуп обязателен из-за дублирующегося hot-блока.
- **Порядок:** на странице главы идут сверху вниз от свежих к старым; вернуть по возрастанию (`.reverse()` как в `mangahub.rs::parse_chapters`). **[проверено: 104,103,101… сверху]**

### PageInfo
| Поле | Источник | Примечание |
|------|----------|------------|
| `index` | порядковый с 1 по порядку в HTML | как в `mangahub.rs` |
| `url` | абсолютный URL из `src`/`data-src` **как есть** (с `?<timestamp>`) | не отбрасывать query. **[проверено]** |
| `headers` | `Referer: https://mangabuff.ru/` | см. §4 |

---

## 4. Заголовки и картинки

- **HTML-запросы (search/chapters/pages):** идут через `base_client` с UA и, если задан токен, заголовком `Cookie: PHPSESSID=…; REMEMBERME=…`. Для публичного контента cookie не обязателен, но безвреден. **[проверено]**
- **URL картинки:** берётся из HTML как есть (`src` или `data-src`), включая хост `c<N>.mangabuff.ru` и `?<timestamp>`. Не конструировать. **[проверено]**
- **Referer:** CDN отдал `HTTP 200` и **с** Referer, и **без** него. Referer не обязателен, но добавляем `Referer: https://mangabuff.ru/` для единообразия с `mangahub.rs`/`remanga.rs`. **[проверено]**
- **Cookie на картинках:** CDN отдал картинку без cookie → для скачивания страниц cookie не нужен. Для 18+ — не проверено. **[проверено для обычного тайтла; 18+ — гипотеза]**

---

## 5. Риски

| Риск | Оценка | Детали |
|------|--------|--------|
| **JS-рендеринг страниц/каталога** | 🟢 снят | Полный список глав и **полный список URL картинок** — в серверном HTML. Headless-браузер **не нужен**. Это главный отличитель от MangaHub. **[проверено]** |
| CDN-slug ≠ site-slug | средний | URL картинок обязательно извлекать из HTML читалки, не строить из slug. Заложено в дизайн (parse_pages). **[проверено]** |
| Дублирование списка глав | низкий | hot-блок + основной список; парсить `a.chapters__item`, дедуп по `(vol,num)`. **[проверено]** |
| Антибот / Cloudflare | низкий/неизв. | Плейн `curl` c обычным UA получил 200 на всех трёх эндпоинтах. Возможен rate-limit при массовом скачивании — использовать существующий `RetryPolicy`. **[проверено: 200; лимиты — гипотеза]** |
| Пагинация длинных тайтлов | низкий/неизв. | На 104 главах пагинации нет. Для 1000+ глав не проверено. **[гипотеза]** |
| Несколько CDN-зеркал (c1/c2/c3) | низкий | На читалке есть переключатель серверов; берём хост из HTML — работает независимо от зеркала. **[частично проверено]** |
| Хрупкость селекторов | средний | Скрап по BEM-классам (`cards__item`, `chapters__item`, `.reader img`) — при рестайле сломается. Чистые `parse_*` на фикстурах смягчают. |
| 18+ за логином | неизв. | Обычные тайтлы доступны без cookie; adult-гейт не проверялся. `base_client` уже умеет слать Cookie. **[гипотеза]** |

---

## 6. Критерии приёмки

1. `cargo run -p mangadl-cli -- test-source mangabuff "berserk"` проходит полный конвейер: search → get_chapters(первый результат) → get_pages(первая глава) и печатает непустые списки на каждом шаге. **[live]**
2. `search("berserk")` возвращает ≥1 `SearchResult` с корректным `manga_id` (slug), `title`, `url`. (Ожидаемые slug'и: `nenasytnyi-berserk`, `nenasytnyi-berserk-2`, `vtoroe-prohozhdenie-berserka`, `varvar-berserk`.)
3. `get_chapters("radi-belosnezhki")` (или иной живой тайтл) возвращает главы по возрастанию, без дублей, с `chapter_id` вида `"1/104"`, `branch_id = None`.
4. `get_pages` для главы `1/104` тайтла `radi-belosnezhki` возвращает 8 страниц с абсолютными URL на `c3.mangabuff.ru/chapters/...` (при неизменности контента). **[live, хрупко к контенту]**
5. **Юнит-тесты `parse_*` на статических фикстурах** (сеть не нужна, PR-гейт `cargo test --workspace`):
   - `parse_search`: карточка `a.cards__item` → slug+title; ссылки шапки (`/manga/top`, `/types/...`) игнорируются.
   - `parse_chapters`: два `chapters__item` (в т.ч. один продублирован hot-блоком) → 1..N уникальных глав, `chapter_id="vol/num"`, порядок по возрастанию.
   - `parse_pages`: смесь `src` (первые) и `data-src` (остальные) → все N страниц по порядку; посторонние `<img>` (аватары/баннеры не на `c<N>.mangabuff.ru/chapters/`) отброшены; query `?ts` сохранён; `Referer` проставлен.

---

## 7. План реализации

**Ключевой вопрос — решён:** JSON-эндпоинт страниц **не нужен**. Полный список URL картинок есть в серверном HTML читалки → **headless-браузер не требуется**, скрап `scraper`-ом достаточен (как `mangahub.rs`).

Шаги:

1. **Фикстуры** — сохранить живой HTML в `mangadl/crates/mangadl-core/tests/fixtures/mangabuff/`:
   - `search.html` (`/search?q=berserk`), `title.html` (`/manga/radi-belosnezhki`), `chapter.html` (`/manga/radi-belosnezhki/1/104`). Можно урезать до релевантных блоков.
2. **Новый модуль** `mangadl/crates/mangadl-core/src/sources/mangabuff.rs` по образцу `mangahub.rs`:
   - Константы `ID/NAME/BASE_URL/NOTES`, `selector()`, `referer_headers()`.
   - `parse_search(html, limit)` — `a.cards__item` → SearchResult (slug из href, title из `.cards__name`, cover из `.cards__img` background-image, url).
   - `parse_chapters(html)` — `a.chapters__item` → ChapterInfo (vol/num из href, name из `.chapters__name`), дедуп по `(vol,num)`, `.reverse()`.
   - `parse_pages(html)` — все `img[src]` и `img[data-src]` с URL, содержащим `mangabuff.ru/chapters/`, в порядке HTML; index с 1; Referer.
   - `struct MangaBuffSource { client, policy }` + `get_text()` + `impl MangaSource` (search: `/search?q=`; get_chapters: `/manga/{id}`; get_pages: `/manga/{id}/{chapter_id}`).
   - Юнит-тесты `#[cfg(test)]` на фикстурах/инлайновом HTML (§6.5).
3. **Регистрация** — `sources/mod.rs`: `pub mod mangabuff;`. В `registry.rs` заменить заглушку `mangabuff` (строка ~184) на конструктор `MangaBuffSource::new(token)`, статус `unverified` → после live-прогона `verified`. Убрать запись из `stubs.rs`.
4. **Проверка** — `cargo test --workspace` (юнит), затем `cargo run -p mangadl-cli -- test-source mangabuff "berserk"` (live) и `doctor`.

Файлы: `sources/mangabuff.rs` (новый), `sources/mod.rs`, `registry.rs`, `sources/stubs.rs`, `tests/fixtures/mangabuff/*`.

---

## Вердикт

🟢 **Зелёный — адаптер реализуем обычным HTML-скрапом, headless не нужен.** Все три эндпоинта — серверный HTML: поиск `GET /search?q=<q>` (карточки `a.cards__item`), список глав `GET /manga/<slug>` (`a.chapters__item`, URL главы `/<vol>/<num>`, веток нет), страницы `GET /manga/<slug>/<vol>/<num>` (картинки в `src`+`data-src` на `c<N>.mangabuff.ru/chapters/…`). Главный «риск» — JS-рендеринг страниц — **снят**: полный список URL картинок присутствует в HTML читалки; единственная тонкость — CDN-slug не равен site-slug, поэтому URL картинок обязательно берём из HTML, а не конструируем.
