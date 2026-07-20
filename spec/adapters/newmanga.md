# Адаптер источника: NewManga (Zenmanga) — `newmanga`

Техническая спека на превращение заглушки `newmanga` в рабочий адаптер
`MangaSource` в `mangadl/crates/mangadl-core`. Контракт трейта — см.
`mangadl/crates/mangadl-core/src/source.rs`. Референс-реализации: `remanga.rs`
(JSON API + ветки перевода страницами) и `senkuro.rs`.

> Легенда достоверности:
> - **[C]** — подтверждено исходником reference-реализации
>   ([`progeroffline/newmanga`](https://github.com/progeroffline/newmanga),
>   Python-клиент того же API).
> - **[H]** — гипотеза, **требует проверки при реализации** живым прогоном из
>   сети пользователя (`record`/QA-панель). Из моей среды API-хосты
>   `api.newmanga.org` / `neo.newmanga.org` недоступны (connect fail / 000),
>   отвечает только `newmanga.org` (200). Reference-клиент **не умеет** тянуть
>   страницы главы — поэтому reader-эндпоинт целиком помечен **[H]**.

---

## 1. Обзор

- **Движок:** собственный JSON REST API (NewManga, он же Zenmanga). Не GroupLE,
  не DLE, не GraphQL. Каталожный поиск — отдельный поисковый бэкенд
  (Meili/Elastic-подобный, ответ `result.hits`). **[C]**
- **Домены** (из `newmanga/constants.py`) **[C]**:
  - Сайт (браузер): `https://newmanga.org`, страница тайтла — `…/p/{slug}`.
  - Поисковый API: `https://neo.newmanga.org` (эндпоинт `/catalogue`).
  - Основной API v2: `https://api.newmanga.org/v2`.
  - CDN картинок: `https://img.newmanga.org` (обложки: `…/ProjectCard/webp/{name}`).
- **Статус доступности:** сайт живой; из сети пользователя API доступен (логин
  захвачен). Из CI/моей среды API-хосты блокируются — офлайн-тесты `parse_*`
  обязаны работать на фикстурах без сети (как у всех адаптеров).
- **Авторизация:** search / список глав / метаданные — **публичны** (reference-
  клиент ходит только с `User-Agent` + `Accept`, без токена). **[C]**
  Cookie-сессия нужна выборочно **[H]**: (а) контент 18+ (adult-тайтлы могут
  скрываться/резаться без логина), (б) платные главы — у главы есть поле
  `price` (см. §3), их страницы без сессии, вероятно, не отдаются. Вывод:
  адаптер **всегда** прокидывает Cookie в `base_client`, если токен есть, но не
  падает без него на публичном контенте.

Токен лежит в `~/.mangalib_downloader/tokens.json` под ключом `newmanga` в виде
строки `"Cookie: <session=…; …>"`. Хелпер `base_client` (`sources/mod.rs`) уже
распознаёт префикс `Cookie: ` и шлёт заголовок `Cookie` вместо `Authorization` —
адаптеру достаточно передать токен как есть.

---

## 2. Эндпоинты

### 2.1 Search — `POST https://neo.newmanga.org/catalogue` **[C]**

- Метод: **POST**, тело JSON. Базовый шаблон — `queries_data.catalogue`,
  переопределяем `query` и `pagination`.
- Тело запроса (минимально достаточное; лишние фильтры можно не слать) **[C для
  формы, H для необязательности полей]**:

```json
{
  "query": "berserk",
  "sort": { "kind": "RATING", "dir": "desc" },
  "pagination": { "page": 1, "size": 24 }
}
```

  Полный шаблон reference-клиента дополнительно содержит блоки фильтров
  (`genres`, `tags`, `type`, `translation_status`, `original_status`,
  `chapters`, `year`, `adult: ["ADULT_13","ADULT_16"]`). Для поиска по названию
  они не нужны; при пустом ответе на голый `{query, pagination}` — добавить
  дефолтный блок фильтров из шаблона **[H]**.
- Пустой запрос у reference-клиента — `query: "*"`.
- **Форма ответа** (ключевые поля) **[C: обёртка; H: точные имена полей hit]**:

```json
{
  "result": {
    "hits": [
      {
        "id": 12345,
        "slug": "berserk",
        "title": { "ru": "Берсерк", "en": "Berserk" },
        "image": { "name": "abc123.webp" },
        "hearts": 9000,
        "branches_count": 2,
        "chapters_count": 364,
        "type": "MANGA",
        "adult": "NONE"
      }
    ],
    "found": 3,
    "total": 3,
    "page": 1
  }
}
```

  Reference-формат `CatalogueResponse` = `{mangas, page, found, total}`, где
  `mangas` строится из `result.hits`. Точные имена полей внутри hit
  (`title.ru` vs `title_ru`, `image.name`, есть ли `chapters_count` прямо в
  hit) — **[H]**, снять фикстурой (§7).

### 2.2 Метаданные тайтла + ветки — `GET https://api.newmanga.org/v2/projects/{slug}` **[C]**

Нужен для получения **веток перевода** (branch id) перед списком глав.

- Ответ — объект проекта; ключевое **[C]**:
  - `slug`, `title` (для отображения), `image.name` (обложка).
  - `branches: [ { id, translators: [...], chapters_total, likes_total,
    is_default, subscription } ]` — список веток перевода. **[C]**
  - `translators[]` внутри ветки → имя команды/переводчика (`team`). Точная
    вложенность (`translator.name` / `team.name`) — **[H]**.

### 2.3 Список глав ветки — `GET https://api.newmanga.org/v2/branches/{branch_id}/chapters` **[C]**

- Query-параметры **[C]**: `page` (с 1), `size` (дефолт 25; берём 100 как в
  remanga для меньшего числа запросов), `reverse` (`true`/`false`).
- **Форма ответа** `ChaptersResponse` = `{ chapters: [...], count }` **[C]**:

```json
{
  "chapters": [
    {
      "id": 987654,
      "tom": 1,
      "number": 3,
      "name": "Глава 3",
      "manga_id": 12345,
      "branch_id": 55,
      "hearts": 12,
      "price": null,
      "translator": "Team X",
      "created_at": "2020-01-01T00:00:00Z",
      "pages": 45
    }
  ],
  "count": 364
}
```

  Поля главы **[C]**: `id`, `tom` (**том**), `number` (**номер**), `name`,
  `branch_id`, `translator`, `price`, `pages` (кол-во страниц в главе).
  Пагинация: тянуть, пока `chapters.len() == size` (как `parse_chapters_page` в
  remanga).

### 2.4 Страницы главы — reader-эндпоинт **[H — весь раздел, обязательна проверка]**

Reference-клиент страницы **не тянет** — эндпоинт публично не документирован.
Наиболее вероятные кандидаты (проверить по порядку живым запросом из сети
пользователя, снять фикстуру):

1. `GET https://api.newmanga.org/v2/branches/{branch_id}/chapters/{chapter_id}`
   → объект главы с массивом `pages`.
2. `GET https://api.newmanga.org/v2/chapters/{chapter_id}` → то же.
3. `GET https://api.newmanga.org/v2/projects/{manga_id}/chapters/{chapter_id}/pages`.

- **Ожидаемая форма `pages[]`** **[H]**: каждый элемент — либо `{ "url": "…" }`
  (готовый абсолютный URL), либо `{ "image": { "name": "…", "width", "height" } }`,
  из которого URL собирается как `https://img.newmanga.org/{bucket}/{name}`, где
  `{bucket}` для страниц глав отличается от обложек (`ProjectCard/webp`) —
  предположительно `manga`/`original`/`webp`. Точный bucket — снять из живого
  ответа reader-эндпоинта или из Network-таба ридера `newmanga.org`.
- Платные главы (`price != null`) без Cookie-сессии, вероятно, вернут 402/403
  или пустой `pages` — трактовать как «нужна авторизация», не как краш.

---

## 3. Маппинг в модели

### SearchResult (из `result.hits[i]`)

| Поле модели       | Источник (hit)                                   | Достоверность |
|-------------------|--------------------------------------------------|---------------|
| `source_id`       | конст. `"newmanga"`                              | —             |
| `manga_id`        | `slug` (нужен для `/v2/projects/{slug}`)         | [C]           |
| `title`           | `title.ru` → `title.en` → `slug`                 | [H] имена     |
| `alt_titles`      | прочие значения из `title.*`, кроме основного    | [H]           |
| `url`             | `https://newmanga.org/p/{slug}`                  | [C]           |
| `cover`           | `https://img.newmanga.org/ProjectCard/webp/{image.name}` | [H] |
| `chapters_count`  | `chapters_count`/`branches[].chapters_total` (если есть в hit) | [H] |
| `extra`           | можно положить `id` (числовой) — пригодится, если reader берёт `manga_id` | [H] |

> Выбор основного title (RU → EN → fallback) идентичен `pick_title` из
> `senkuro.rs` — переиспользовать паттерн, если `title` приходит как словарь
> языков.

### ChapterInfo (из `chapters[i]`)

| Поле модели   | Источник (chapter)                | Достоверность |
|---------------|-----------------------------------|---------------|
| `chapter_id`  | `id` (число → строка, `py_str`)   | [C]           |
| `volume`      | `tom`                             | [C]           |
| `number`      | `number`                          | [C]           |
| `name`        | `name` (trim; может быть `null`)  | [C]           |
| `team`        | `translator` (или имена из ветки) | [C]           |
| `branch_id`   | `Some(branch_id.to_string())`     | [C]           |

### PageInfo (из reader-ответа) **[H]**

| Поле модели | Источник                                             |
|-------------|------------------------------------------------------|
| `index`     | `enumerate + 1` (страницы без URL пропускать, индекс не сбрасывать — как в `remanga::parse_pages`) |
| `url`       | `page.url` **или** собранный `img.newmanga.org/{bucket}/{name}` |
| `headers`   | `{ "Referer": "https://newmanga.org/" }` (см. §4)    |

### Ветки и «уникальные главы»

- **Ветки перевода есть** → `branch_id` заполняется всегда. Поток идентичен
  remanga: `search` → `/v2/projects/{slug}` (ветки) → по каждой ветке
  `/v2/branches/{id}/chapters` страницами → объединить.
- Уникальность глав для «актуальнее = больше глав» считает агрегатор по
  `(volume, number)` = `(tom, number)` — адаптеру специально ничего делать не
  нужно, только честно отдать `volume`/`number` строками.

---

## 4. Заголовки / картинки

- Запросы к API: `User-Agent` + `Accept: application/json, text/plain, */*`
  (уже ставит `base_client`) + `Cookie` при наличии токена. **[C]**
- Скачивание страниц с `img.newmanga.org`: почти наверняка нужен
  `Referer: https://newmanga.org/` (типовая защита CDN манги, как у remanga/
  webtoons). Кладём в `PageInfo.headers`. **[H — подтвердить: скачать 1 страницу
  без и с Referer]**. Cookie при скачивании публичных страниц, вероятно, не
  нужен; для платных — нужен.
- URL обложки строится из относительного `image.name` + CDN-базы; URL страниц —
  либо абсолютный из ответа, либо `img.newmanga.org/{bucket}/{name}` (bucket
  уточнить, §2.4).

---

## 5. Риски

- **[H] Reader-эндпоинт неизвестен** — главный риск. Reference-клиент его не
  реализует; публичной доки нет. Снимается одним живым прогоном ридера из сети
  пользователя (Network-таб / `record`).
- **Геоблок / доступность API** — `api.newmanga.org` и `neo.newmanga.org` не
  резолвятся/не отвечают из части сетей (в т.ч. из моей среды и, вероятно, CI).
  Значит: live-проверка только из сети пользователя; юнит-тесты — строго на
  фикстурах.
- **Rate-limit / антибот** — reference-клиент ловит `502`/`429` на `/catalogue`
  как «too many requests». Переиспользовать `http::request_with_retries` +
  `RetryPolicy` (уже уважает 429/5xx/Retry-After).
- **Пагинация** — и поиск (`pagination.page/size`), и главы (`page/size`)
  страничные; для глав тянуть до неполной страницы.
- **Платный / adult контент** — `price` у главы и adult-флаги; без Cookie часть
  страниц/тайтлов недоступна. Обрабатывать как управляемую ошибку источника, не
  ронять поиск (агрегатор ловит per-source).
- **Хрупкость имён полей hit** — поисковый бэкенд может менять форму; парсер
  писать терпимо (`get(...).and_then(...)`, `unwrap_or_default`), как в remanga.
- **JS-рендеринг** — только для сайта-SPA; API отдаёт чистый JSON, парсить HTML
  не нужно.

---

## 6. Критерии приёмки (AC)

1. **Live-pipeline** (из сети пользователя):
   `cargo run -p mangadl-cli -- test-source newmanga "berserk"` проходит все
   шаги `search → chapters → pages → download` (скачка первой страницы) с
   `ok=true`; `titles_found > 0`, `chapters_found > 0`, `pages_found > 0`,
   `sample_page_urls` непустой. (Devtools-пайплайн — `devtools::run_site_test`.)
2. **Юнит-тесты `parse_*` на фикстурах** (без сети, идут в CI
   `cargo test --workspace`):
   - `parse_search` → корректные `manga_id`(slug)/`title`/`url`/`cover` из
     сохранённого `catalogue`-ответа; уважает `limit`.
   - `parse_branches` → список `(branch_id, team)` из `/v2/projects/{slug}`.
   - `parse_chapters_page` → `chapter_id`/`volume(tom)`/`number`/`branch_id`;
     тест пагинации (неполная страница = конец).
   - `parse_pages` → нумерация с 1, страницы без URL пропускаются с сохранением
     индекса (порт теста `page_without_link_keeps_numbering` из remanga);
     `Referer` проставлен.
3. **Реестр:** `newmanga` уходит из `stubs::STUBS`, регистрируется как
   `Verified` (или `Unverified` до live-подтверждения reader), порядок в
   `all_source_ids` сохранён (тест `priority_order_matches_python` обновить).
4. `cargo fmt` чисто, `cargo clippy -- -D warnings` без предупреждений.

---

## 7. План реализации

**Файлы:**
- Новый `mangadl/crates/mangadl-core/src/sources/newmanga.rs` — по образцу
  `remanga.rs`: `const API/NEO/IMG_CDN`, `pub const ID/NAME/BASE_URL`, чистые
  `parse_search` / `parse_branches` / `parse_chapters_page` / `parse_pages` на
  сыром тексте, `struct NewMangaSource { client, policy }` + `impl MangaSource`.
- `sources/mod.rs` — добавить `pub mod newmanga;`.
- `registry.rs` — убрать `newmanga` из `stubs::STUBS`; добавить `entry(...)` с
  `newmanga::ReMangaSource`-аналогом; поправить `STUBS` (станет 6 записей) и
  тест `priority_order_matches_python` (порядок тот же, статус меняется).
- `stubs.rs` — удалить `StubMeta` для `newmanga`, размер массива `7 → 6`.

**Переиспользовать (не писать заново):**
- `super::base_client` — клиент с UA/Accept + Cookie-из-токена (готово).
- `super::{py_str, str_or_empty}` — Python-совместимое чтение грязных полей.
- Паттерн `pick_title` из `senkuro.rs` — если `title` придёт словарём языков.
- `http::request_with_retries` + `http::RetryPolicy` — сеть с ретраями 429/5xx.
- `crate::record::tap(url, &text)` — вызывать в `get_text`, чтобы `record`
  снимал фикстуры (как в remanga).
- Поток `search → projects/{slug} (ветки) → branches/{id}/chapters (страницами)`
  копируется из `remanga::get_chapters` почти 1:1 (сменить URL и имена полей).

**Порядок работ:**
1. Снять фикстуры из сети пользователя:
   `cargo run -p mangadl-cli -- record newmanga "berserk"` — сохранит сырые
   ответы `catalogue`, `projects/{slug}`, `branches/{id}/chapters` в
   `record::default_fixtures_dir()`. **Reader-ответ снять отдельно** (см. §2.4):
   определить реальный эндпоинт страниц через Network-таб ридера, затем
   зафиксировать; уточнить bucket картинок и необходимость `Referer`.
2. Написать `parse_*` под реальные фикстуры (заменив [H]-имена полей на факт).
3. Юнит-тесты `parse_*` на урезанных фикстурах (AC-2). `cargo test --workspace`
   офлайн-зелёный.
4. Собрать `struct`+`impl MangaSource`, подключить в `mod.rs`/`registry.rs`.
5. Live-прогон `test-source` из сети пользователя (AC-1); если reader/Referer
   отличаются от гипотез — поправить `parse_pages`/`get_pages`.
6. Выставить статус в реестре `Verified` после зелёного live-прогона (до этого —
   `Unverified`). `cargo fmt` + `cargo clippy -D warnings`.

**Открытые вопросы к снятию при реализации (все [H]):** точные имена полей в
`result.hits`; вложенность `translators`/`team`; reader-эндпоинт и форма
`pages`; bucket CDN для страниц; необходимость `Referer`/`Cookie` при скачивании.
