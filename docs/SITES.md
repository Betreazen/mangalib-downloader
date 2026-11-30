# SITES.md — справочник источников

Актуальное состояние реестра (`mangadl-core/src/registry.rs`) — 13 источников
(newmanga удалён: сайт закрыт 2026-11), все реализованы, заглушек нет. Статус
`verified` = живой полный pipeline
подтверждён из CLI; `unverified` = адаптер рабочий, но live-путь ограничен
(сеть/логин/мост) — см. заметки.

| Сайт | id | Тип API | Статус | Авторизация | Особенности |
| --- | --- | --- | --- | --- | --- |
| MangaLib | `mangalib` | JSON `api.cdnlibs.org` (site_id=1) | verified | токен для 18+/лицензий | Referer + probe живого CDN |
| YaoiLib | `yaoilib` | тот же API, site_id=2 | verified | токен для 18+ | — |
| HentaiLib | `hentailib` | тот же API, site_id=4 | verified | токен обязателен (18+) | — |
| ReManga | `remanga` | JSON `api.remanga.org/api/v2` | verified | токен для платных | ветки = издатели; пагинация по `next`; развороты флаттенятся; Referer |
| Senkuro | `senkuro` | GraphQL `api.senkuro.com` | verified | — | Tachiyomi-срез; главы одним списком |
| InkStory / manga.ovh | `inkstory` | JSON `api.inkstory.net` v2 | unverified | — | **DNS + Anubis, 2026-11-29** (см. ниже); вне «поиска по всем» и doctor (D55), адресно и в QA — да |
| MangaHub.ru | `mangahub` | HTML-скрапинг | verified | — | главы рендерит JS → **headless-мост (GUI)** |
| MangaDex | `mangadex` | REST v5 `api.mangadex.org` | unverified | — | нужен НЕ-браузерный UA; ветка = команда; офиц. главы недоступны (лицензия); гео-блок из части сетей |
| ReadManga / MintManga | `readmanga` | GroupLE HTML | unverified | **Cookie обязателен** (DDoS-Guard) | домен ротируется: рабочее зеркало `a.zazaza.me`; `.ru` → `1.readmanga.club` мёртв (NOT FOUND, см. ниже) |
| MangaBuff | `mangabuff` | HTML-скрапинг | unverified | — | всё в серверном HTML; CDN-slug ≠ site-slug |
| MangaPoisk | `mangapoisk` | Laravel+Inertia (JSON в `data-page`) | unverified | — | HTML-unescape `data-page`; главы per_page=50 |
| Com-x.life | `comx` | DLE HTML | unverified | **логин обязателен** (Cookie) | глава = **ZIP-архив** (распаковка в download.rs); CDN троттлит бандлы 20+ МБ |
| WEBTOON | `webtoons` | HTML-скрапинг (локаль en) | unverified | — | картинки в `data-url`, **обязателен Referer** |

Живая скачка валидной картинки подтверждена на 11/14 (до закрытия inkstory); comx качает под логином;
mangahub — через мост в GUI. Пометка `unverified` у рабочих сайтов
сознательная: их live-путь не проходит из чистого CLI (мост/логин/гео), и
`verified` давал бы ложные регрессы в `doctor`.

## Детали, которые легко забыть

- ***Lib-семейство**: один хост `api.cdnlibs.org`, разница — `site_id` и домен
  читалки. `img2.imglib.info` мёртв — рабочий CDN выбирается probe'ом из
  `imageServers`, картинкам нужен Referer.
- **inkstory**: «шифрование» CDN — не шифр, а обфускация URL: у UUID страницы
  подменена версия-ниббл (позиция 14 имени файла), `deobfuscate_image_url`
  возвращает туда `4`. **Букву-маркер сайт меняет** (была `s`, с июля 2026 —
  `x`), поэтому правило — «любой не-hex символ → `4`», а не конкретная буква.
  Симптом поломки: страницы падают на диск как `NNN.bin`, отчёт рапортует
  «готово», библиотека показывает 0 глав. Предохранитель в `download.rs`
  теперь валит такую главу вместо тихого «успеха».
- **mangahub**: поиск `/suggestions` и страницы `/read/{id}` — обычный HTML;
  только список глав — SPA (мост). Плашка «главы удалены правообладателем»
  распознаётся и даёт внятную ошибку.
- **newmanga** — **закрыт 2026-11** («Сайт NewManga закрыт навсегда»), адаптер
  удалён из реестра (D65). Для истории: главы тянули v2 постранично (`/api/v3/chapters/all` —
  устаревший набор без перезалитых глав!); страницы `GET
  /api/v3/chapters/{id}/pages` + `/storage/origin_proxy/…` обычным reqwest;
  JWT у сайта нет вовсе — авторизация только Basic.
- **mangapoisk**: канонический хост `mangapoisk.me` (`.live` 301-редиректит);
  нужен явный `Accept`-заголовок.
- **readmanga**: сессионный Cookie ловится окном логина; из-под VPN может не
  резолвиться DNS (у сайта анти-VPN на уровне DNS). **Рабочее зеркало с
  2026-11-30 — `a.zazaza.me`** (так ReadManga подписан на главной grouple.co;
  в SSO это `siteId=1`): поиск, тайтл и глава отдаются и без куки.
  `readmanga.ru` 301 → `1.readmanga.club` (`siteId=13`) отвечает
  `404 NOT FOUND` (nginx, text/plain) на всё, кроме `/internal/auth`, — с
  любой сети и UA. Цепочка входа (curl): `a.zazaza.me/internal/auth` → 302
  `3.grouple.co/internal/auth/sso?siteId=1` → 302
  `/internal/auth/login?siteId=1&targetUri=/login/continueSso?siteId=1…`
  (форма POST `/login/authenticate`, кука GroupLe `JSESSIONID`); после входа
  `continueSso` возвращает на зеркало, и уже **зеркало** ставит свою сессию.
  Кука GroupLe зеркалу не годится. Если окно осталось на профиле GroupLe
  (пользователь был залогинен там раньше), окно входа само один раз
  переходит на `a.zazaza.me/internal/auth` — SSO узнаёт сессию и сразу
  возвращает на зеркало (`token_capture.rs`, `session_step`). Хост окна
  меряем по SLD (`1.grouple.co` → `grouple`), куки GroupLe в jar не берём.
  Как выглядит URL завершения SSO на зеркале, без пароля не проверить.
  **Конец входа приходит без загрузки страницы** (JS/XHR, тост «Вход
  произведен»), а куки сессии HttpOnly — в `document.cookie` их нет. Поэтому
  куки окна входа читаются **опросом раз в 1.5 с** (`start_cookie_poll`,
  readmanga/comx/cookie-токены), а не только по загрузке страницы; в лог (debug)
  идут имена/домены/пути кук без значений и итог проверки (HTTP-статус, есть ли
  гостевой маркер).
  **Ротация remember-me (2026-11-30).** Сессия — Spring Security persistent
  remember-me: `remember_me` одноразовый, вход по нему выдаёт через
  `Set-Cookie` новый `remember_me` и `JSESSIONID`; повтор старого значения
  сервер считает кражей и гасит **все** сессии пользователя (и в браузере).
  Статичный `Cookie` из tokens.json сжигал вход со второго запроса (curl: 1-й
  запрос — залогинен, дальше гость). Теперь адаптер и проверка входа шлют куки
  через общий на процесс jar (`session_jar.rs`, `CookieStore` reqwest — ловит
  и `Set-Cookie` редиректов), изменения уходят в приёмник ротации: GUI
  сохраняет новый jar через `account_hub::save_token`, только если в хранилище
  ещё прежний (`persist_rotation`), CLI `login-check` — в тот же `--tokens`.
  Без приёмника (сервер, `test-source`) `remember_me` не шлём вовсе: новое
  значение некуда сохранить. **Вход ReadManga — только на этом устройстве**
  (`session_jar::device_local`): один jar на двух устройствах ротировался бы
  каждым, и повтор чужого устаревшего значения погасил бы все сессии. Токен
  лежит в `meta` аккаунта (не в outbox), входящие записи `SiteToken` и
  мастер-токен readmanga игнорируются, своя прежняя синкнутая запись при
  открытии аккаунта переезжает в локальный вход и гасится tombstone. В
  Настройках подпись «вход только на этом устройстве». comx не ротирует
  (DLE) — синкается.
- **comx**: `/engine/ajax/…/chapters/download` → `{data:"//…zip"}`; Cloudflare
  `cf_clearance` + сессия — только с залогиненным Cookie.
- **remanga** (API v2 с 2026-11, старый `/api/...` отдаёт 404): списки — в
  `results`, тайтл и глава — объект без обёртки `content`; `count` молча
  режется до 50, поэтому конец пагинации — только `next: null`, а не
  «страница короче запрошенной» (иначе список глав обрывался на 50);
  `avg_rating` бывает строкой. Топ — `ordering=-score`: `-rating` в v2 стал
  сырым средним (наверху «10.0 при 60 голосах»).
- **IP дата-центров**: remanga и mangabuff отвечают 403 на запросы из сети
  GitHub Actions (с домашнего IP работают; senkuro — временами), mangadex
  гео-блокирует часть сетей. В nightly HTTP 403 помечается ⛔ «блок IP» и не
  считается регрессом — иначе моргающий блок дёргал бы issue через ночь.
- **inkstory** (с 2026-11): `api.inkstory.net` снят с DNS, сам сайт закрыт
  DDoS-Guard + Anubis (proof-of-work; 403 на любой User-Agent). Обычным
  HTTP-клиентом не чинится — нужен headless-мост. Адаптер
  оставлен (unverified), из «поиска по всем» и doctor исключён (D55, проверено
  2026-11-29 с ПК, tvd и tidewill): мёртвый хост держал
  бы каждый поиск до таймаута.
- **hentailib**: без токена `/manga/{slug}/chapter` отдаёт 404 на любой
  главе (поиск и список глав — анонимно). В nightly не участвует.
- **mangadex**: WAF режет браузероподобный спуф-UA → 400; шлём свой честный UA.
  Главы с `externalUrl` и `pages: 0` — официальные (лицензия), качаются только
  фанатские. В топ-100 (Ф4) НЕ участвует — гео-блок из части сетей делает
  каталог ненадёжным (решение ТЗ №11: mangadex опционален, зафиксирован пропуск).
- **топ-100 (catalog_top)**: живой регресс — шаг `catalog` в per-site прогоне
  (`test-source`/`test-all`/QA-панель): у трёх сайтов ниже обязан быть зелёным,
  у остальных — «каталога нет» без сети. Детали: mangalib — `/api/manga?sort_by=views` (rate_avg
  отдаёт малоголосные «десятки»), 60/стр; remanga —
  `api/v2/search/catalog/?ordering=-score`, 30/стр; senkuro — GraphQL
  `mangas(orderBy:{field:SCORE})`, интроспекция закрыта, поля подобраны по
  ошибкам-подсказкам, числа голосов у API нет (votes=0, не взвешивается).

## Выброшенные источники (были в ТЗ/разведке — в реестре их нет)

| Сайт | Причина |
| --- | --- |
| Shikimori | база метаданных, сканы не хостит (meta-only — не загрузчик) |
| RanobeLib | ранобэ = текст, не страницы-картинки |
| AnimeLib | аниме = видео |
| Desu.me | домен мёртв (502) на момент разведки |
| MANGA Plus | protobuf API + XOR-шифрование картинок + IP/гео-бан — не вписывается в модель |

## Токены и мастер-аккаунты

Dev-путь: окно логина в приложении (захват JWT/cookie из webview) или ручная
вставка Bearer; всё в `~/.mangalib_downloader/tokens.json` (не в репозитории).

**Проверка входа** (`mangadl-core/src/login.rs`, CLI `login-check`, D65): вход
нужен только *Lib, ReManga, ReadManga, Com-x, NewManga — остальным «не нужен».
*Lib — `GET api.cdnlibs.org/api/auth/me` (+ `exp` JWT без сети); ReManga —
`GET api.remanga.org/api/v2/users/current/` с Bearer из куки **`auth:token`**
(старая кука `token` — не вход); Com-x — на главной ссылка `action=logout`
и `login__name`, заглушка `/_c` = протух; ReadManga — у гостя в шапке
`href='/internal/auth'` (зеркало узнаём редиректом: reqwest снимает Cookie
при смене хоста). Окно входа ReadManga открывает `a.zazaza.me/internal/auth`
(старый `readmanga.ru` уводит на мёртвый `1.readmanga.club`).

**Прод-подход (предпочтительный):** один мастер-аккаунт на сайт, его токен
подставляется для всех пользователей — не заставляем каждого регистрироваться.
Токены хранить в секрет-менеджере/ENV, не в репозитории.
