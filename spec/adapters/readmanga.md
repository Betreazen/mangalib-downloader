# Адаптер `readmanga` — ReadManga / MintManga (движок GroupLE)

> Спека для реализации адаптера `MangaSource` в `mangadl` (Rust).
> Цель: превратить заглушку `stubs::readmanga` в рабочий источник.
> Референс-контракт: `mangadl/crates/mangadl-core/src/source.rs`.
> Шаблоны: `sources/mangahub.rs` (HTML-скрап через `scraper`),
> `sources/remanga.rs` (структура/`parse_*` на фикстурах), `sources/mod.rs`
> (`base_client`: Cookie-заголовок для сессионных сайтов).

Легенда: 🟢 подтверждено чтением исходников совместимого скрапера
(keiyoushi/extensions-source `GroupLe.kt`, актуальная ветка `main`),
🟡 гипотеза — проверить при реализации с захваченной кукой,
🔴 известный риск.

Ключевой внешний референс (сверен построчно): актуальный GroupLE-скрапер
Tachiyomi/Mihon —
`keiyoushi/extensions-source: lib-multisrc/grouple/src/eu/kanade/tachiyomi/multisrc/grouple/GroupLe.kt`.
Ниже все селекторы/эндпоинты/регэкспы взяты оттуда (движок один на
readmanga/mintmanga/selfmanga/seimanga/usagi), поэтому 🟢, а не 🟡.

---

## 1. Обзор

- **Движок:** GroupLE — единый бэкенд для семейства сайтов (ReadManga,
  MintManga, SelfManga, SeiManga, Usagi). Один парсер работает на всех;
  различие — только `base_url`. 🟢
- **Домены (подвижные):**
  - Витрина/каталог: `https://readmanga.ru` (домен ротируется: исторически
    `.live`, `.io`, `.me`; заглушка сейчас держит `readmanga.live`). 🔴
  - После логина сессия/контент может уезжать на новый auth-домен GroupLE
    `https://a.zazaza.me` (туда же оседают куки). 🟡 — проверить, с какого
    домена реально отдаётся HTML тайтла под захваченной кукой.
  - CDN картинок: `t*.zazaza.me`, `one-way.work` (токен не нужен, см. §4),
    плюс относительные `/static/...` от базового домена. 🟢
- **DDoS-Guard:** перед сайтом стоит DDoS-Guard. Голый корень без служебных
  кук `__ddg*` отдаёт 404. Значит, любой запрос (search/chapters/pages)
  обязан нести куки DDoS-Guard, иначе — 404/челлендж. 🔴
- **Авторизация:** захвачена как **Cookie-сессия**
  (`JSESSIONID` + `remember_me` + `exp_user` + `sso_timeout_1` + `__ddg*`).
  В `tokens.json` лежит под ключом `readmanga` в виде строки
  `Cookie: JSESSIONID=…; remember_me=…; __ddg1_=…; …`.
  `base_client` (`sources/mod.rs`) видит префикс `Cookie: ` и шлёт остаток
  как HTTP-заголовок `Cookie` (а не `Authorization: Bearer`). Это ровно то,
  что нужно GroupLE + DDoS-Guard. 🟢 (механика base_client), 🟡 (достаточность
  набора кук для контента — проверить живьём).
- **JSON API нет.** Всё — HTML-скрапинг (`scraper`), плюс регэксп по JS-массиву
  в HTML читалки (как в `mangahub.rs`, только читалка через `rm_h.readerInit`). 🟢

---

## 2. Эндпоинты

Во всех запросах: заголовки `Cookie` (обязателен), `Referer: {base}/`,
браузерный `User-Agent`. Редиректы reqwest следует по умолчанию (в GroupLE
это норма при ротации домена — см. §5).

### 2.1 search

- **URL:** `GET {base}/search/advancedResults?q={query}&offset=0` 🟢
  - `offset` = `50 * (page-1)` — постранично по 50; для адаптера берём первую
    страницу и режем до `limit`.
  - **Важно:** `/search/suggestion` отдаёт 404 (зафиксировано в заметке проекта
    и в заглушке) — **не использовать**. Правильный путь — `advancedResults`. 🟢
- **Форма ответа:** HTML-каталог. Карточки: `div.tile`. Внутри карточки:
  - `h3 > a` → `href` (абсолютный или относительный; slug = первый сегмент
    пути), атрибут `title` = отображаемое название. 🟢
  - `img.lazy` → `data-original` = обложка; в URL заменить `_p.` → `.`
    (миниатюра → полный размер). 🟢
  - пагинация: наличие `a.nextLink` (нам не нужно для limit). 🟢
- **Прямой slug/URL:** если пользователь дал ссылку `https://…/<slug>` — это
  просто `GET {base}/<slug>` и разбор как страницы тайтла (см. 2.2). 🟢
  (в референсе — префикс `slug:`; нам нужно лишь уметь принять slug как
  `manga_id`).

### 2.2 chapters (список глав = страница тайтла)

- **URL:** `GET {base}/{slug}` — список глав живёт на **той же** странице
  тайтла (отдельного эндпоинта нет). 🟢
- **Строки глав (селектор):**
  `tr.item-row:has(td > a):has(td.date:not(.text-info))` 🟢
  (фильтр `td.date:not(.text-info)` отсекает будущие/платные-заглушки).
- **Из строки:**
  - `a.chapter-link` → `href` (URL главы, относительный
    `/{slug}/vol{N}/{M}`), `text()` = имя главы, атрибут `title` = переводчик
    (`… (Переводчик), …`). 🟢
  - `td.item-title` → атрибут `data-num`; **номер главы = `data-num` / 10**
    (напр. `7005` → `700.5`). 🟢
  - `td.d-none` (последний) → дата `dd.MM.yy` (нам не обязательна). 🟢
  - **Том:** отдельного поля в таблице нет — берём из `href` (сегмент
    `vol{N}`). 🟢
- **`user_hash` для параметра читалки:** на странице тайтла в `<script>` есть
  `user_hash`; регэксп `user_hash.+'(.+)'` → значение. К URL каждой главы
  добавляется `?d={user_hash}&mtr=true`, либо `?mtr=true`, если хэша нет. 🟢
  Этот суффикс важен: `mtr=true` снимает возрастное предупреждение и отдаёт
  читалку с картинками; `d=` привязан к сессии. Храним готовый суффикс в
  `chapter_id`/`branch_id`-независимо (см. §3).

### 2.3 pages (страницы главы)

- **URL:** `GET {base}{chapter_href}?d={user_hash}&mtr=true` (или `?mtr=true`). 🟢
- **Форма:** HTML читалки. В теле страницы — JS-инициализация массива картинок:
  `rm_h.readerInit( [ … ] , …)` или (старый вариант) `rm_h.readerDoInit( [ … ] )`.
  Адаптер должен поддержать **оба** маркера. 🟢
- **Алгоритм извлечения (порт из GroupLe.kt):** 🟢
  1. Найти в HTML первый из маркеров `rm_h.readerInit(` / `rm_h.readerDoInit(`.
  2. Взять подстроку от маркера до ближайшего `);`.
  3. Регэксп на каждую запись картинки: `'.*?','.*?',".*?"`
     (три части: `[part0, part1, part2]` — снять кавычки, `split(',')`).
  4. Собрать URL по правилам:
     - `part1` пусто **и** `part2` начинается с `/static/` → `{base}{part2}`;
     - иначе если `part1` заканчивается на `/manga/` → `{part0}{part2}`;
     - иначе → `{part1}{part0}{part2}`.
  5. Если в URL нет `://` — приписать `https:`.
  6. Если URL содержит `one-way.work` — обрезать query (`?…`): этому CDN токен
     не нужен.
  7. Финальная замена `//resh` → `//h` (нормализация зеркала).
- **Платная глава:** если маркеров нет, но есть `form.purchase-form` или
  `div.alert` — глава платная; вернуть пустой список / понятную ошибку
  `SourceError`. 🟢🔴
- **Обновлённый дизайн:** если маркеров нет и это не платная — верстка читалки
  сменилась → ошибка «нужно обновить адаптер» (сигнал к правке регэкспа). 🔴

---

## 3. Маппинг в модели (`source.rs`)

### SearchResult
| Поле | Источник | Прим. |
|------|----------|-------|
| `source_id` | `"readmanga"` | |
| `manga_id` | slug = первый сегмент `href` из `h3 > a` | ключ для 2.2/2.3 |
| `title` | атрибут `title` у `h3 > a` | fallback: текст ссылки/slug |
| `alt_titles` | (опц.) со страницы тайтла `#alt-names-dialog … .py-1` | в поиске обычно пусто → `[]` 🟡 |
| `url` | `{base}/{slug}` | |
| `cover` | `img.lazy@data-original`, `_p.`→`.` | 🟡 может быть относительным — привести к абсолюту |
| `chapters_count` | `None` в поиске | GroupLE не отдаёт счётчик в каталоге; узнаётся только через 2.2 |
| `extra` | (опц.) можно положить сырой `href` | |

### ChapterInfo
| Поле | Источник | Прим. |
|------|----------|-------|
| `chapter_id` | относительный `href` главы (`/{slug}/vol{N}/{M}`) | по нему строится 2.3; суффикс `?d&mtr` добавляется в `get_pages`, а `user_hash` — вычислять в `get_chapters` и прокинуть (напр. через `extra`/поле team-независимо) 🟡 |
| `volume` | `N` из сегмента `vol{N}` в `href` | «» если сегмента нет |
| `number` | `data-num` / 10, нормализовать (`700.0`→`700`, `699.5`) | как `num()` в inkstory/mangahub |
| `name` | `text()` ссылки, срезать `" новое"` и префикс-название тайтла | косметика, не критично |
| `team` | атрибут `title` ссылки, чистка `(Переводчик)` | команда перевода |
| `branch_id` | `None` | см. ниже |

**Ветки перевода у GroupLE.** Таблица глав — **плоская**: одна строка = одна
глава (основной перевод), альтернативные переводы на витрине списком не
разведены на стабильные `branch_id`. Поэтому `branch_id = None`, а команда
кладётся в `team`. 🟢/🟡

**«Актуальнее = больше уникальных глав».** Так как список уже уникален по
`(vol, num)` (одна строка на главу), `aggregator._unique_chapter_count`
считает его напрямую без дедупликации веток — совместимо с ядром. 🟢

**Передача `user_hash` в pages.** `user_hash` берётся из страницы тайтла
(шаг 2.2), а `get_pages` вызывается отдельно. Варианты (выбрать при
реализации): (а) вычислять `user_hash` заново коротким GET страницы тайтла из
`get_pages` (просто, +1 запрос); (б) прокинуть в `ChapterInfo.extra`
(экономнее, но `extra` в текущей модели у `ChapterInfo` **нет** — есть только у
`SearchResult`; значит либо (а), либо зашить суффикс прямо в `chapter_id`).
Рекомендация: 🟡 **(а)** — проще и без расширения god-node модели; `mtr=true`
без `d=` часто достаточно, `d=` — лишь если контент за сессией.

### PageInfo
| Поле | Источник |
|------|----------|
| `index` | 1-based (enumerate + 1), как в остальных адаптерах |
| `url` | собранный по §2.3 абсолютный URL картинки |
| `headers` | `Referer: {base}/` (+ UA, см. §4) |

---

## 4. Заголовки и картинки

- **Cookie — обязателен на всех запросах** (DDoS-Guard + сессия). Даёт
  `base_client` из строки `Cookie: …` в `tokens.json[readmanga]`. Без него —
  404/челлендж. 🔴
- **Referer:** `{base}/` на HTML-запросах и на скачивании картинок
  (`PageInfo.headers`). Без Referer CDN `zazaza.me` может отдавать 403. 🟢
- **User-Agent:** браузерный (`config::USER_AGENT`). Референс отдельно шлёт на
  картинки `Mozilla/5.0 (Windows NT 6.3; WOW64)` и умеет спец-UA `arora` для
  некоторых стран/регионов — держать в уме как тумблер при 403. 🟡🔴
- **`mtr=true`** в URL главы — снимает возрастную заглушку читалки. Обязателен
  для получения массива картинок. 🟢
- **`one-way.work`** — картинки без токена: обрезаем query-строку. 🟢

Заголовки картинок скачивает мультисорс-путь `sources/download.py`/`download.rs`
по абсолютному URL с `PageInfo.headers` — Cookie туда тянуть не нужно (CDN на
Referer), кроме случая, если zazaza.me потребует куку 🟡.

---

## 5. Риски

| # | Риск | Severity | Митигация |
|---|------|----------|-----------|
| R1 | **DDoS-Guard**: без `__ddg*` — 404; WebFetch/боты режутся | 🔴 CRITICAL | Cookie из захвата обязателен; live-проверка только с реальной кукой; в тестах — офлайн-фикстуры |
| R2 | **Ротация домена**: 301/`internal/redirect`, `/list?` просит «сменить домен» | 🔴 HIGH | `base_url` вынести в константу; при 301 на другой GroupLE-домен — следовать редиректу (reqwest по умолчанию); задел на смену домена без правки кода |
| R3 | **Хрупкая верстка**: сайт недавно переехал на новый дизайн (`.cr-*`), список глав `tr.item-row`, читалка `rm_h.readerInit` | 🔴 HIGH | Селекторы/регэкспы вынести в константы; юнит-тесты на фикстурах; при 0 глав/0 картинок — явная ошибка «обновить адаптер» |
| R4 | **Смена формата JS читалки** (`readerDoInit`→`readerInit`, был баг с пропавшей `[`) | 🟡 MED | Поддержать оба маркера; при отсутствии — диагностическая ошибка |
| R5 | **Ротация/протухание сессии**: `sso_timeout_1` истекает, `remember_me` может не сработать | 🔴 HIGH | Ловить 401/403/404 «под кукой» → просить перезахват токена (dev-окно); прод: мастер-аккаунт (SITES.md) |
| R6 | **Платные/отложенные главы**: `form.purchase-form`/`div.alert` | 🟡 MED | Детектить и пропускать с понятной `SourceError`, не роняя источник |
| R7 | **CDN 403 без нужного UA/Referer** | 🟡 MED | Всегда слать Referer; при 403 — переключить UA (см. §4) |

---

## 6. Критерии приёмки

1. **Live (с захваченной кукой в `tokens.json[readmanga]`):**
   `cargo run -p mangadl-cli -- test-source readmanga "berserk"` →
   поиск непустой, `get_chapters` > 0, `get_pages` первой главы > 0, exit 0.
   (аналог DoD-2 для остальных сайтов). 🟡 — зависит от валидной куки.
2. **Юнит-тесты (офлайн, без сети) — как в `mangahub.rs`/`remanga.rs`:**
   - `parse_search`: из HTML c `div.tile` извлекает slug, title (атрибут
     `title`), cover (`_p.`→`.`); дубликаты slug схлопываются; `limit` режет.
   - `parse_chapters`: из `tr.item-row` берёт `href`, `data-num`/10 → number,
     `vol{N}` → volume, `title` → team; строки без `td.date` игнорируются.
   - `user_hash`: регэксп `user_hash.+'(.+)'` достаёт хэш из `<script>`.
   - `parse_pages`: на фикстуре `rm_h.readerInit([...])` и на фикстуре
     `rm_h.readerDoInit([...])` собирает корректные абсолютные URL по всем
     ветвям §2.3 (protocol-relative → https; `one-way.work` без query;
     `//resh`→`//h`; `/static/` от base); индексы с 1.
   - платная глава (`form.purchase-form`) → пустой список / ошибка.
3. **Гейт:** `cargo fmt --check`, `cargo clippy -- -D warnings`,
   `cargo test --workspace` зелёные (офлайн). 🟢
4. **Реестр:** `readmanga` переезжает из `stubs::STUBS` в полноценный
   `entry(...)`; правятся зависящие тесты (см. §7).

---

## 7. План реализации

**Новый файл:** `mangadl/crates/mangadl-core/src/sources/readmanga.rs`
(шаблон — `mangahub.rs`: `scraper::{Html,Selector}` + чистые `parse_*`,
плюс регэксп читалки как в разделе pages `mangahub`, но по `rm_h.readerInit`).

Шаги:

1. **Константы:** `ID="readmanga"`, `NAME="ReadManga / MintManga"`,
   `BASE_URL="https://readmanga.ru"` (🔴 сверить актуальный рабочий домен под
   кукой; заглушка держит `.live`), `NOTES` про GroupLE/DDoS-Guard.
2. **`parse_search(html, limit) -> Vec<SearchResult>`** — селекторы §2.1.
3. **`parse_chapters(html) -> Vec<ChapterInfo>`** — селекторы §2.2; хелпер
   `num_from_data_num` (÷10, нормализация как `inkstory::num`); `volume`
   из `href` (`vol(\d+)`); `team` из `title`.
4. **`extract_user_hash(html) -> Option<String>`** — регэксп
   `user_hash.+'(.+)'` (крейт `regex` уже в графе — сверить в Cargo.toml,
   иначе строковый поиск как `grab_num` в mangahub).
5. **`parse_pages(html) -> Vec<PageInfo>`** — алгоритм §2.3 (оба маркера,
   сборка URL, `one-way.work`, `//resh`→`//h`, детект платной).
6. **`ReadMangaSource`**: `new(token)` → `base_client(USER_AGENT, token)`;
   `search`/`get_chapters`/`get_pages` (в `get_pages` — GET страницы тайтла для
   `user_hash` **или** только `mtr=true`, см. §3, вариант (а)).
   `status()` → `Unverified` до успешного live-прогона (как `mangadex`),
   затем `Verified`.
7. **Реестр `registry.rs`:** добавить `entry(readmanga::ID, …, can_download=true,
   Unverified, …)`; поправить тесты: `priority_order_matches_python` (readmanga
   уже в списке — порядок сохранить), `statuses_for_doctor_are_correct`
   (`stub_count` 7 → **6**), `downloadable_only_filters…` (readmanga теперь
   **качается** — убрать из «absent», добавить в «present»).
8. **`stubs.rs`:** удалить элемент `readmanga` из `STUBS` (`[StubMeta; 7]` →
   `[…; 6]`); тест `stub_methods_raise_not_implemented` использует `STUBS[0]`
   (был readmanga) — переориентировать на новый `STUBS[0]` (`mangabuff`).
9. **`mod.rs`:** `pub mod readmanga;`.
10. **Фикстуры HTML:** инлайн-строки в `#[cfg(test)]` (как в `mangahub.rs`) —
    минимальные `div.tile`, `tr.item-row`, и два JS-снимка читалки. Реальные
    сэмплы под кукой можно снять командой `record readmanga "<q>"` и обрезать.

**Headless НЕ нужен.** Массив картинок лежит в HTML как аргумент
`rm_h.readerInit(...)` — берётся регэкспом без исполнения JS (это и делает
референсный GroupLe.kt, чисто Jsoup+regex). Puppeteer в некоторых сторонних
скраперах — избыточность; наш путь — `scraper` + `regex`/строковый поиск. 🟢

---

## Вердикт

🟡 **Реализуемо, средняя сложность — но с внешней зависимостью от валидной
куки.** Все эндпоинты и парсинг подтверждены построчно по актуальному
GroupLE-скраперу (keiyoushi `GroupLe.kt`): search →
`/search/advancedResults?q=`, главы → `div tr.item-row` на странице тайтла,
картинки → регэксп по `rm_h.readerInit`/`readerDoInit` (headless не нужен).
Ключевые пути: `sources/readmanga.rs` (новый, шаблон `mangahub.rs`),
правки `registry.rs`/`stubs.rs`/`mod.rs`, фикстуры в юнит-тестах.
Главные риски: **DDoS-Guard** (без кук — 404, live-проверка и WebFetch
блокируются), **ротация домена/сессии** (readmanga.ru↔zazaza.me,
`sso_timeout` истекает → перезахват) и **хрупкий HTML** нового `.cr-*`-дизайна.
