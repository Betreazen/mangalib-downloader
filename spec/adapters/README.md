# Спеки адаптеров источников (бывшие заглушки)

Спеки под реализацию адаптеров `MangaSource` для сайтов, которые сейчас в реестре
как заглушки. Каждый файл — самодостаточная спека: обзор, эндпоинты, маппинг в
модели (`SearchResult`/`ChapterInfo`/`PageInfo`), заголовки/картинки, риски,
критерии приёмки, план реализации.

Контракт (менять god-nodes `source.rs` нельзя, ARCHITECTURE §2): адаптер реализует
`search(query, limit)` → `get_chapters(manga_id)` → `get_pages(manga_id, chapter)`,
авторизацию шлёт через `base_client` (уже умеет `Bearer` и `Cookie: …`). Логин по
всем сайтам уже захвачен в `~/.mangalib_downloader/tokens.json`.

## Сводка и рекомендованный порядок

Порядок = быстрая победа → сложное. Делать **по одному**: спека → «да» → код
(`<id>.rs` по шаблону `mangahub.rs`/`remanga.rs`) → перенос из `STUBS` в реестр →
офлайн юнит-тесты `parse_*` на фикстурах → live `test-source <id> "<query>"`.

| # | Адаптер | Вердикт | Тип | Авторизация | Ключевая сложность |
|---|---------|---------|-----|-------------|--------------------|
| 1 | [mangabuff](mangabuff.md) | 🟢 | HTML-скрап | не нужна (публично) | slug картинок ≠ slug сайта — URL брать из HTML |
| 2 | [mangapoisk](mangapoisk.md) | 🟢 | Laravel+Inertia (JSON в `data-page`) | не нужна | HTML-unescape `data-page` + пагинация глав |
| 3 | [webtoons](webtoons.md) | 🟢 | HTML-скрап | не нужна | картинки в `data-url`, **обязателен Referer** |
| 4 | [newmanga](newmanga.md) | 🟡 | JSON REST API | публично (18+/платно — Cookie) | эндпоинт **страниц** не подтверждён (1 live-прогон) |
| 5 | [readmanga](readmanga.md) | 🟡 | GroupLE HTML | **Cookie обязателен** (DDoS-Guard) | ротация домена/сессии, хрупкий HTML |
| 6 | [comx](comx.md) | 🟡 | DLE HTML | Cookie (+ Cloudflare `cf_clearance`) | **страницы = ZIP-архив**, не список URL |
| 7 | [mangaplus](mangaplus.md) | 🔴 | Protobuf API | device-secret (не Cookie) | **XOR-шифрование картинок** + IP-бан |

## Сквозные архитектурные находки (важно до кодинга)

Два сайта **ломают текущую модель** «страница = прямой URL картинки» (`PageInfo`
= `index/url/headers`, а `download.rs` качает по URL и пишет байты как есть):

- **comx** — читалка отдаёт главу **ZIP-архивом** (`/engine/ajax/…/chapters/download`
  → `{data:"//…zip"}`), а не списком URL. Не ложится в `get_pages → Vec<PageInfo>`.
  Нужно либо найти пер-страничную читалку (live-проверка), либо согласованно
  доработать пайплайн (распаковка) — затрагивает god-node. До этого можно завести
  `comx` как `Unverified` с рабочими search/chapters.
- **mangaplus** — картинки **XOR-зашифрованы** (`encryptionKey` hex → XOR-поток).
  У `PageInfo` **нет поля под ключ**, `download.rs` не делает пост-обработку.
  Рекомендация в спеке: ключ во фрагменте URL с маркером (`#mpxor=`) + расшифровка
  в downloader. Отложено (см. вердикт 🔴).

Вывод: **mangabuff/mangapoisk/webtoons/newmanga/readmanga** вписываются в текущую
архитектуру без правки god-nodes. **comx/mangaplus** требуют отдельного решения по
доставке страниц (архив/шифрование) — их браться в последнюю очередь и отдельной
согласованной фичей.

## Референсы, найденные при разведке

- newmanga — `progeroffline/newmanga` (эндпоинты API восстановлены оттуда)
- readmanga — `keiyoushi/extensions-source` GroupLe.kt (Mihon/Tachiyomi)
- comx — `smutchev/comx-downloader` (эндпоинты 1:1)
- mangaplus — `keiyoushi` MangaPlus.kt, `parasquid/manga_plus-api`
- mangabuff/mangapoisk/webtoons — подтверждено живыми запросами при разведке
