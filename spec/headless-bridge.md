# Спека: Headless-мост для mangahub и newmanga

Кросс-адаптерная инфраструктурная фича: единый **headless-мост** (реальный браузер
через уже имеющийся Tauri-webview), который разблокирует **два** оставшихся
источника — `mangahub` и `newmanga`. Оба упираются в одну и ту же стену:
данные отдаёт только исполненный в браузере JS / пройденный анти-бот-челлендж,
чего `reqwest`/`scraper` (ядро) сделать не могут.

> Статус на 2026-07-20: 11/14 источников качают валидный JPEG. Остались
> `mangahub` (главы в JS-SPA) и `newmanga` (поиск за DDoS-Guard) — **обоим нужен
> этот мост**. См. также `spec/adapters/newmanga.md`.
>
> **Реализовано 2026-07-20** (Фазы 0–2, офлайн-часть): `bridge.rs` в ядре
> (трейт + `NoBridge` + глобальная точка `set_global`/`global` — реестр/сервис
> не тронуты, god-nodes 1:1), `WebviewBridge` в `mangadl-tauri` (скрытое окно
> `bridge`, init-скрипт, IPC `bridge_result`, capability `headless-bridge`),
> mangahub `get_chapters` через мост, newmanga: Basic-auth («логин:пароль» в
> tokens.json), same-origin `/api/v2`, формы `{items,count}`, поиск через
> in-page fetch. Отличия от текста спеки: вместо `eval_js` — структурный
> `FetchSpec` (CSP сайтов режет eval), вместо прокидки через `create_source` —
> глобальная точка (одно webview на приложение; сигнатуры не меняются).
>
> **Live-прогоны 2026-07-20: AC-2 и AC-3 ЗАКРЫТЫ.** Поправки по факту:
> (1) IPC из удалённых страниц не работает (`__TAURI__` не инъектится) — канал
> возврата переведён на `document.title` с чанкованием (ack через `eval`);
> (2) окно моста видимое: в скрытом WebView2 стоят rAF/IntersectionObserver и
> ленивые SPA-компоненты не рендерятся; (3) mangahub: `test-source "наруто"` —
> 702 главы + JPEG (плашка «главы удалены правообладателем» распознаётся);
> (4) newmanga: API-поиск v3 закрыт SmartCaptcha (`X-Captcha-Token`) — поиск
> скрейпит фронт-каталог `/titles?query=` через мост; главы v2 постранично
> (v3 `chapters/all` — устаревший набор без перезалитых глав), страницы
> `GET /api/v3/chapters/{id}/pages` + `/storage/origin_proxy/…` обычным reqwest
> (мост нужен только поиску); `test-source "ванпанчмен"` — 25 страниц + WebP.
> Basic-auth нужен только платным главам. Статус newmanga остаётся `unverified`
> в реестре сознательно: CLI без моста не ищет, и `verified` дал бы ложный
> регресс в CLI-`doctor`.

Легенда: **[проверено]** — подтверждено живой разведкой `curl`/DevTools 2026-07-20;
**[гипотеза]** — предположение, уточняется при реализации.

---

## 1. Проблема (почему без браузера никак)

### mangahub
- Список глав уехал в лениво-подгружаемый webpack-компонент `<chapter-list>`.
  Серверный HTML страницы `/title/{slug}/chapters` — пустой каркас без ссылок
  `/read/{id}`. **[проверено]**
- Доступного JSON-эндпоинта нет: все угаданные пути (`/api/…chapters`,
  `/ajax/…`, `/title/{slug}/chapters/list`) → 404. **[проверено]**
- SSR для краулеров нет (Googlebot-UA, `?_escaped_fragment_=` → пусто), мобильного
  домена нет, sitemap — только по тайтлам, chunk-map webpack обфусцирован. **[проверено]**
- Что **работает** без моста: поиск (`/suggestions?query`) и читалка `/read/{id}`
  (серверный HTML, картинки в `data-src`) — то есть `search` и `get_pages` уже
  готовы, дыра **только** в `get_chapters`.

### newmanga
- Авторизация — **HTTP Basic Auth**: фронт шлёт `Authorization: "Basic " +
  btoa(login+":"+password)`. Логин/пароль лежат в `localStorage.credentials`
  открытым текстом; JWT в хранилище нет вовсе. Значит «токен» = логин/пароль,
  захватывать нечего. **[проверено]**
- API переехал на **same-origin**: `api.newmanga.org`/`neo.newmanga.org` без
  публичного DNS (и через DoH пусто), а `newmanga.org/api/v2/*` работает. GET
  `/api/v2/projects/{slug}` → 200 (главы/ветки достижимы). **[проверено]**
- Дыра **только** в поиске: `POST /api/v3/search` наглухо режется **DDoS-Guard**
  (401 с пустым телом + переустановка `__ddg`-кук — это ответ анти-бота, запрос не
  доходит до приложения). Не помогает ни Basic-auth, ни свежие `__ddg` текущего IP,
  ни `Origin`/`Referer`. DDoS-Guard пропускает GET, но душит **POST** от
  не-браузера. **[проверено]**
- Формы API сменились: список глав отдаёт `{items, count}` (не `{chapters,count}`
  как в старой спеке) — уточнить при реализации. **[проверено, что items/count]**

**Вывод.** У обоих нужен реальный браузер ровно для **одного шага**: у mangahub —
отрисовать список глав; у newmanga — выполнить поиск, пройдя DDoS-Guard. Остальное
(search/pages у mangahub; projects/chapters/pages у newmanga через `/api/v2` +
Basic-auth) ядро делает само.

---

## 2. Решение — headless-мост поверх Tauri-webview

**Ключевая экономия:** в проекте **уже есть** встроенный webview — окно захвата
токенов (`mangadl-tauri/src/token_capture.rs`, фича `devtools`). Оно умеет
открывать сайт в реальном движке и инъектировать JS. Переиспользуем его как
**headless-мост**, а не тащим отдельный Chromium (~150 МБ).

Идея: адаптер, которому нужен браузер, зовёт не `reqwest`, а абстракцию
`HeadlessBridge`. Мост:
1. навигирует webview на страницу сайта (браузер сам проходит DDoS-Guard/JS);
2. по необходимости **исполняет переданный JS** в контексте страницы (напр.
   `fetch` к API — он унаследует пройденный челлендж и куки браузера) **или**
   ждёт отрисовки DOM и отдаёт готовый HTML / перехваченный XHR;
3. возвращает результат (HTML / JSON / значение eval) в ядро, где обычный
   `parse_*` его разбирает.

Так «грязь» браузера остаётся в одном месте (Tauri), ядро `mangadl-core` — как и
требует ARCHITECTURE §11 — **остаётся платформонезависимым**, а god-nodes
(`source.rs`) не меняются.

---

## 3. Архитектура и контракт

### 3.1 Трейт в ядре (новый, НЕ god-node)
`mangadl-core` объявляет абстракцию (реализацию не содержит):

```text
trait HeadlessBridge: Send + Sync {
    async fn run(&self, req: BridgeRequest) -> Result<BridgeResult, SourceError>;
}

BridgeRequest {
    url: String,                 // куда навигировать (origin сайта)
    eval_js: Option<String>,     // JS, возвращающий строку (напр. await fetch(...).text())
    wait_for: WaitCondition,     // Selector(css) | XhrUrlContains(substr) | Timeout(ms)
    timeout_ms: u32,
}
WaitCondition = Immediate | Selector(String) | XhrUrlContains(String) | ...
BridgeResult { html: Option<String>, value: Option<String>, captured: Vec<(String,String)> }
```

- **Два режима.** (A) *Scrape*: навигировать + дождаться `wait_for` + вернуть
  отрисованный `html` (mangahub). (B) *Eval*: навигировать на origin + выполнить
  `eval_js` (in-page `fetch` к API) + вернуть `value` (newmanga-поиск).
- Точную форму `BridgeRequest`/`BridgeResult` финализировать в Фазе 1 (держать
  минимальной — YAGNI).

### 3.2 Внедрение в адаптеры (без правки god-node `MangaSource`)
- Адаптеры `mangahub`/`newmanga` держат `bridge: Option<Arc<dyn HeadlessBridge>>`.
- Если `None` → возвращают текущую внятную ошибку («нужен headless-режим»)
  (поведение как сейчас — регресса нет).
- Если `Some` → используют мост для проблемного шага.
- Как мост доходит до адаптера: расширить конструктор источников в
  `registry.rs::create_source` — принимать не только `token`, но и опциональный
  «контекст» (`token` + `Option<Arc<dyn HeadlessBridge>>`). Это правка **реестра**
  и мест вызова (`service`/`devtools`/`commands`), но **не** трейта `MangaSource`
  и **не** DTO. `MangaSource` остаётся 1:1.

### 3.3 Реализации моста
- **`WebviewBridge` в `mangadl-tauri`** (основная, за фичей `devtools`):
  переиспользует машинерию окна логина — скрытое/фоновое webview-окно, навигация,
  инъекция скрипта, ожидание, возврат значения через IPC. Desktop (Win/*nix);
  Android — отдельно (webview есть, но lifecycle сложнее — v2, см. риски).
- **`NoBridge` в ядре** (дефолт): `run()` → `SourceError` «headless недоступен».
  Используется в чистом CLI без Tauri.
- **(Опционально, later) `ChromiumBridge`** на `chromiumoxide`/`fantoccini` за
  отдельной фичей — чтобы `mangadl-cli` тоже мог headless без Tauri. Тяжелее
  (внешний Chromium), делаем только если понадобится CLI-путь. **[гипотеза по нужде]**

---

## 4. Что делать по mangahub

Дыра только в `get_chapters`. Шаги:
1. `bridge.run({ url: "{BASE}/title/{slug}/chapters", wait_for:
   Selector(".chapters__…"|"a[href^=/read/]") или XhrUrlContains("chapter"),
   ... })`.
2. Из результата взять **либо** отрисованный HTML (тогда парсим ссылки `/read/{id}`
   + «Том/Глава» существующим `parse_chapters`), **либо** перехваченный XHR-JSON
   (тогда написать маленький `parse_chapters_json`). Что именно доступно — решить
   в Фазе 2 живой проверкой (что webview реально отдаёт после отрисовки).
3. `search`/`get_pages` не трогаем — уже рабочие.

Итог: mangahub → полностью рабочий (search+chapters+pages+скачка).

---

## 5. Что делать по newmanga

Дыра только в поиске. Шаги:
1. **Basic-auth в ядре.** Токен newmanga = `login:password` (не Cookie/Bearer).
   Научить клиент newmanga слать `Authorization: Basic base64(login:password)`.
   Хранить как `credentials` в `tokens.json` (формат уточнить — напр.
   `"Basic login:password"` или отдельное поле). **Не хардкодить пароль в коде.**
2. **Same-origin база.** Переключить адаптер на `newmanga.org/api/v2/*` для
   projects/chapters/pages (GET проходит DDoS-Guard). Перемапить сменившиеся формы
   (`{items,count}`, поля глав, reader-эндпоинт — сверить live с Basic-auth).
3. **Поиск через мост.** `bridge.run({ url: "https://newmanga.org/",
   eval_js: "return await (await fetch('/api/v3/search', {method:'POST',
   headers:{'Content-Type':'application/json','Authorization':'Basic …'},
   body: JSON.stringify({query,pagination})})).text()" })`. In-page `fetch`
   наследует пройденный DDoS-Guard-контекст браузера → 200 + JSON каталога.
4. Разобрать JSON поиска в `SearchResult` (уже есть `parse_search` под форму
   `result.hits` — сверить с текущей).

Итог: newmanga → рабочий (поиск через мост; главы/страницы через `/api/v2` +
Basic-auth). **Оговорка:** если DDoS-Guard начнёт душить даже in-page `fetch` —
добавить паузы/повтор навигации; при жёсткой капче — деградация до «поиск иногда».

---

## 6. Риски

| # | Риск | Severity | Митигация |
|---|------|----------|-----------|
| 1 | **Android-headless** сложнее (lifecycle webview, фоновые окна) | 🔴 HIGH | v1 — только desktop; Android — отдельной фазой или fallback «поиск-только» |
| 2 | **Хрупкость**: сайты меняют вёрстку/защиту → мост ломается | 🔴 HIGH | `wait_for`/селекторы в константах; при пустом результате — явная ошибка, не тихий 0; мониторить `doctor` |
| 3 | **DDoS-Guard эволюционирует** (душит и webview) | 🟡 MED | паузы, повтор навигации, прогрев; крайний случай — деградация функции |
| 4 | **CLI без Tauri** не получит headless (мост живёт в Tauri) | 🟡 MED | `NoBridge` → внятная ошибка; опц. `ChromiumBridge`-фича для CLI (later) |
| 5 | **Производительность/ресурсы**: webview тяжелее HTTP | 🟢 LOW | звать мост только для 2 источников и только на нужном шаге; кэшировать результат на сессию |
| 6 | **Конкурентность/lifecycle** скрытого окна (одно на приложение) | 🟡 MED | сериализовать запросы к мосту (очередь/мьютекс), таймауты, аккуратное закрытие |
| 7 | **newmanga: хранение пароля** (Basic) | 🟡 MED | в `tokens.json` (и так не в репозитории, .gitignore); не логировать; не хардкодить |

---

## 7. Критерии приёмки

1. **Инфраструктура.** Ядро объявляет `HeadlessBridge` + `NoBridge`; `mangadl-tauri`
   даёт `WebviewBridge`; реестр/сервис прокидывают опциональный мост в источники.
   `MangaSource` и DTO (`source.rs`) **не изменены**. `cargo test --workspace`
   (офлайн) зелёный; без моста mangahub/newmanga дают прежнюю внятную ошибку.
2. **mangahub** (live, с мостом): `test-source mangahub "<q>"` проходит
   search → **get_chapters > 0** → get_pages → скачка валидного JPEG.
3. **newmanga** (live, с мостом + Basic-auth): `test-source newmanga "<q>"`
   проходит search (через мост) → get_chapters (via `/api/v2`) → get_pages → скачка
   валидного JPEG.
4. **Изоляция.** Один сбой моста не роняет агрегатный поиск (ловится по источнику).
   `doctor`/`test-all` показывают статусы честно.
5. `cargo fmt` + `cargo clippy -D warnings` чисто. Юнит-тесты `parse_*` для новых
   разборов (mangahub-chapters, newmanga-search-shape) — на фикстурах, без сети.

---

## 8. План реализации (фазы + грубые оценки)

- **Фаза 0 — Каркас моста (инфра), ~1–2 дня** 🔴
  - Трейт `HeadlessBridge` + типы `BridgeRequest/Result` + `NoBridge` в ядре.
  - `WebviewBridge` в `mangadl-tauri` на базе окна логина (навигация + eval + wait
    + возврат по IPC).
  - Прокинуть `Option<Arc<dyn HeadlessBridge>>` через `create_source`/`service`/
    `commands`. Контракт-тесты.
- **Фаза 1 — mangahub, ~0.5 дня** 🟢
  - `get_chapters` через мост (scrape/захват XHR) + `parse_chapters(_json)` + тест.
  - Live-прогон, снять статус `stub/`unverified` → `verified`.
- **Фаза 2 — newmanga, ~0.5–1 день** 🟡
  - Basic-auth в клиенте; same-origin `/api/v2`; перемап форм (`items/count`,
    reader); поиск через мост (`eval_js` fetch); `parse_*` + тесты.
  - Live-прогон; статус → `verified` (или `unverified` до подтверждения).
- **Фаза 3 (опц.) — CLI-headless / Android**, по потребности.

**Итого:** ~2 дня инфры + ~1–1.5 дня на оба сайта = **~3–3.5 дня** до «оба
работают» на desktop.

---

## 9. Альтернативы (рассмотрены)

- **Полный `chromiumoxide`/Playwright headless** — работает и в CLI, но внешний
  Chromium (~150 МБ), тяжелее, хуже для Android. Отложено как опц. фича.
- **Держать mangahub/newmanga «поиск-только»** (метаданные видны, скачка нет) —
  ноль работы, но функция неполная. Приемлемо как «не делать».
- **RE-разбор webpack-чанка mangahub / обход DDoS-Guard на POST у newmanga без
  браузера** — хрупко и, для newmanga, упирается в TLS/JS-fingerprint DDoS-Guard;
  экономии мало, риск высокий. Отклонено.

---

## Вывод

🟡 **Реализуемо, средняя-крупная фича; ядро остаётся платформонезависимым, god-nodes
не трогаются.** Оба сайта разблокируются **одним** мостом поверх уже существующего
Tauri-webview: mangahub — рендер списка глав, newmanga — прохождение DDoS-Guard на
поиске (дальше Basic-auth + `/api/v2`, уже разгаданы). Разовая инфра ~1–2 дня + по
полдня-день на сайт. Без моста — никак: это их SPA/анти-бот-защита, а не пробел в
адаптерах. Аутентификация и API-формы обоих уже разведаны — реализация не
исследовательская, а инженерная.
