# S1 — сервер, вход через Google, синхронизация

Статус: **реализовано** (2026-11-29, ветка `v3-s1`; отчёты
`docs/v3/reports/S1-0*.md`). План —
[plans/2026-11-29-v3-s1-plan.md](../plans/2026-11-29-v3-s1-plan.md); его
раздел «Решения плана» уточняет эту спеку (§16 ниже). Живой вход через
Google — приёмка пользователем по `docs/v3/S1-SIM.md`. Обзор —
[v3-overview](2026-11-29-v3-overview-design.md), решения —
[DISCUSSION](../../v3/DISCUSSION.md). Ниже `Dn` ссылается на них.

## 1. Цель и границы

S1 даёт аккаунт и синхронизацию **на уровне ядра и IPC**. Интерфейс к ним
рисует S2. S1 считается сделанным, когда два клиента (в тестах — два
процесса с разными папками) входят в один аккаунт, работают офлайн и после
сети сходятся к одному состоянию, а все IPC-команды S1 закреплены
контракт-тестами.

**Входит:** крейты `mangadl-sync`, `mangadl-account`, `mangadl-server`;
Google-вход на ПК; ник; синхронизация состояния тайтлов, историй, настроек
и логинов сайтов; мастер-токены; отчёты о сбоях; проверка минимальной
версии клиента; CLI-админка; бэкапы; импорт v2; окно входа на сайты в релизе.

**Не входит:** UI (S2), серверный трекер и SSE (S3), инвентарь, удалённые
команды, трей, updater (S4), Android-вход (S5).

## 2. Крейты

```text
mangadl/crates/
  mangadl-sync     общие типы протокола + LWW-слияние (чистые функции, без IO)
  mangadl-account  клиент: локальная БД аккаунта, outbox, синк-клиент, импорт v2
  mangadl-server   axum-сервер + CLI `mangadl-server serve|admin|backup`
  mangadl-core     как было; + uid в manga.json
  mangadl-tauri    + auth (loopback), IPC S1, keyring
```

- SQLite через **rusqlite (bundled)** и на клиенте, и на сервере. Одна
  библиотека: sqlx и rusqlite в одном workspace конфликтуют за
  `links = "sqlite3"`. При 10 пользователях одного соединения под
  `Mutex` + `spawn_blocking` хватает. Миграции — `PRAGMA user_version` и
  список SQL-шагов в коде.
- Серверные зависимости: axum, tokio, tower-http (trace, limit), rusqlite,
  jsonwebtoken (RS256), reqwest (JWKS), aes-gcm, rand, uuid (v7), clap,
  tracing.
- Клиентские: rusqlite, reqwest (уже в core), keyring,
  tauri-plugin-opener (системный браузер).

## 3. Модель данных синхронизации (`mangadl-sync`)

Синхронизируется плоский набор **записей**. Одна запись — одно поле
состояния, которое может меняться независимо.

```rust
struct Record {
    kind: Kind,          // см. таблицу
    scope: String,       // uid тайтла или "" для глобальных
    key: String,         // ключ внутри scope
    value: Option<serde_json::Value>, // None = tombstone (удалено)
    updated_at: i64,     // unix-МИЛЛИсекунды, ставит устройство
    device: String,      // id устройства-автора (разрешает ничью)
}
```

| kind | scope | key | value |
| --- | --- | --- | --- |
| `tracked` | uid | `""` | `bool` |
| `progress` | uid | `""` | `{chapter, page}` |
| `read` | uid | `"<том>-<номер>"` | `{}` |
| `bookmark` | uid | `"<глава>:<стр>"` | `{chapter, page, note}` |
| `reader` | uid | `""` | `{rtl, mirror, mode, zoom}` |
| `title` | uid | `""` | `{title, norm_title, sources{}, cover_url, adult}` |
| `search` | `""` | норм. запрос | `{q}` |
| `recent` | `""` | uid или `source:manga_id` | `{title, cover_url, source_id, manga_id}` |
| `setting` | `""` | имя настройки | значение |
| `site_token` | `""` | source_id | `{token}` |

- **LWW по записи:** побеждает больший `updated_at`; при равенстве —
  больший `device` (детерминированно на всех сторонах). `merge(a, b)` —
  чистая функция, общая для клиента и сервера.
- **Удаления — tombstones** (`value: None`). Это закрывает долг v2:
  удалённая закладка и снятая отметка «прочитано» больше не возвращаются.
  Tombstone хранится как обычная запись, без сборки мусора: объём —
  килобайты.
- **Часы устройств.** Сервер не принимает `updated_at` больше
  `server_now + 5 мин`: такая запись прижимается к `server_now`. Так
  убежавшие вперёд часы не «замораживают» поле навсегда.
- `TitleState` из v2 остаётся проекцией для фронта: собирается из записей
  тайтла, IPC-формы `state_get`/`state_patch` не меняются
  (`ipc_contract.rs` продолжает их держать). Секунды v2 переводятся в
  миллисекунды на границе.
- История `search` и `recent` обрезается до 50 последних. Обрезку делает
  клиент: он пишет tombstones на лишние, и они синхронизируются как обычно.
- `setting` синхронизирует `theme`, `makeCbz`, `skipExisting`,
  `trackerHours`, `adult`, `reports`. `outputRoot` и автозапуск остаются на
  устройстве.

## 4. Идентичность тайтла

Сейчас тайтл = имя папки `Library/<safe_name(title)>`, а `title` берётся с
сайта, откуда скачали первым, поэтому на разных устройствах папки одного
тайтла называются по-разному.

- В `manga.json` добавляется `uid: String` (UUIDv7, `serde(default)`). Его
  ставит `ensure_title`; старым тайтлам без `uid` его выдаёт миграция при
  первом запуске v3.
- Запись `title` несёт `sources` (пары `source_id → manga_id`) и
  `norm_title`.
- **Склейка дублей на сервере.** Принимая новую запись `title`, сервер
  ищет у этого пользователя тайтл с общей парой `(source_id, manga_id)`.
  Если такого нет, ищет тайтл с равным `norm_title`, но склеивает только
  при условии, что источники у них не пересекаются по сайту: два разных
  `manga_id` одного сайта означают два разных тайтла. Нашёл — записывает **алиас**
  `new_uid → old_uid`, переносит записи (LWW) и отдаёт алиас в ответе
  синка. Клиент переписывает `uid` в `manga.json` и ключи в своей БД.
  Алиасы хранятся, поэтому поздно пришедшие записи со старым uid тоже
  попадают по адресу.
- Папка на диске при этом не переименовывается: её имя — локальное дело
  устройства, связь идёт через `uid`.

## 5. Локальная БД аккаунта (`mangadl-account`)

```text
<app_data>/accounts/<user_id>/account.db
  records(kind, scope, key, value, updated_at, device, PRIMARY KEY(kind,scope,key))
  outbox(kind, scope, key)        -- изменённое и ещё не отправленное
  aliases(from_uid, to_uid)
  meta(key, value)                -- cursor, user, nick, device_id, last_sync
```

- Каждое локальное изменение — транзакция: upsert в `records` через
  `merge` и строка в `outbox`.
- `state.json` в `Library/<тайтл>/` v3 больше **не пишет**. Импорт v2
  (раздел 9) их читает, файлы остаются на диске нетронутыми: к ним можно
  откатиться.
- Выход из аккаунта (D6): удаляется сессия из keyring и папка
  `accounts/<user_id>/`. `Library/` не трогается. Перед удалением, если
  outbox не пуст и сеть есть, выполняется последний синк. Если сети нет —
  предупреждение «N несинхронизированных изменений пропадут».
- Логины сайтов на устройстве: `accounts/<user_id>/tokens.json` (тот же
  формат и атомарная запись, что в v2) — кэш эффективных токенов для
  `registry::create_source`. Общий `~/.mangalib_downloader/tokens.json`
  читается только импортом v2.

## 6. Протокол (HTTP API v1)

JSON, HTTPS. Каждый запрос несёт `X-MangaDL-Version`. Клиент ниже
`MIN_CLIENT_VERSION` получает `426` с текстом «обновите приложение».
Авторизация: `Authorization: Bearer <session>`.

| Метод | Путь | Тело → ответ |
| --- | --- | --- |
| GET | `/v1/health` | → `{version, min_client}` (без авторизации) |
| POST | `/v1/auth/google` | `{id_token, device:{name, platform}}` → `{session, user:{id, nick?}, device_id}` |
| POST | `/v1/auth/logout` | → `204`, сессия устройства отозвана |
| GET | `/v1/me` | → `{id, nick?, email}` |
| PUT | `/v1/me/nick` | `{nick}` → `{nick}` или `409` (занят) / `422` (правила) |
| POST | `/v1/sync` | `{cursor, push:[Record]}` → `{cursor, pull:[Record], more, aliases:[{from,to}]}` |
| GET | `/v1/tokens/master` | → `{source_id: token}` для JWT-сайтов |
| POST | `/v1/reports` | `{items:[{source_id?, step, kind, count, app_version}]}` → `204` |

- **Синк за один запрос.** Сервер применяет `push` через `merge`
  (по записи; проигравшая запись просто не меняет хранимое), каждой
  изменённой записи даёт следующий `seq` (монотонный счётчик на
  пользователя) и возвращает всё, что изменилось с `seq > cursor`, кроме
  записей самого этого запроса. `cursor` — последний выданный `seq`.
  Пачки: `push` ≤ 500 записей, `pull` ≤ 2000 с флагом `more`; клиент
  повторяет запрос, пока `more`.
- `site_token` в БД сервера лежит зашифрованным (AES-256-GCM, ключ
  `MANGADL_TOKEN_KEY` из окружения, свой nonce на запись). По проводу
  ходит открытым внутри HTTPS и отдаётся только устройствам владельца.
- **Мастер-токены (D32):** таблица `master(source_id, from_user)`.
  `/v1/tokens/master` в момент запроса подставляет **текущий** личный
  токен `from_user`, поэтому перелогин админа обновляет мастер сам. Список
  источников, которым разрешён мастер, зашит: mangalib, yaoilib, hentailib,
  remanga. Эффективный токен на клиенте = личный, иначе мастер.
- Ошибки — `{error: "<код>", message: "<по-русски, для человека>"}`.
- Лимиты: тело ≤ 2 МБ; не больше 60 запросов в минуту на сессию
  (tower-governor), `/v1/auth/google` — 10 в минуту на IP.

## 7. Вход через Google на ПК

1. Клиент поднимает `TcpListener` на `127.0.0.1:0`, генерирует PKCE
   `code_verifier`/`challenge` и `state`.
2. Открывает системный браузер (`tauri-plugin-opener`) на
   `accounts.google.com/o/oauth2/v2/auth` со scope `openid email profile`,
   `redirect_uri=http://127.0.0.1:<port>`. Встроенный webview не годится:
   Google блокирует OAuth в нём (`disallowed_useragent`).
3. Браузер возвращается на loopback с `code`. Клиент проверяет `state`,
   показывает в браузере страницу «Можно вернуться в MangaDL» и меняет
   `code` на токены в `oauth2.googleapis.com/token`. Client ID типа
   «Desktop app»: его secret по документации Google не считается
   секретом и вшивается в сборку.
4. Клиент отправляет `id_token` на `/v1/auth/google`. Сервер проверяет
   подпись по JWKS Google (кэш по `Cache-Control`), `aud` = client_id,
   `iss`, `exp`, `email_verified`, затем email по allowlist в БД. Чужой
   email получает `403` «аккаунт не допущен — напишите администратору».
5. Сервер создаёт или находит пользователя по `sub` и заводит устройство
   с сессией: 256-битный случайный токен, в БД хранится только его
   SHA-256. Сессия скользящая: каждый запрос продлевает её на 180 дней.
   Офлайн клиент живёт сколько угодно (D6), сессия проверяется только при
   обращении к серверу.
6. Клиент кладёт сессию в Windows Credential Manager (`keyring`,
   сервис `MangaDL`, имя `<server>/<user_id>`). Если ник пустой, фронт
   показывает онбординг (S2).

Таймаут ожидания браузера — 5 минут, отмена из UI закрывает listener.

## 8. Ник (D20)

`^[A-Za-zА-Яа-яЁё0-9_]{3,24}$`, уникален без учёта регистра (колонка
`nick_lower` с UNIQUE). Меняется через тот же `PUT /v1/me/nick`. Аватар
генерируется на клиенте из ника и на сервере не хранится.

## 9. Импорт v2 (D13, D22)

`mangadl-account::import_v2`:

1. **Скан** (без записи): тайтлы `Library/*/manga.json` + `state.json`,
   `~/.mangalib_downloader/tokens.json`, настройки v2 (их передаёт фронт
   из localStorage `mangadl.settings.v2`) → сводка «N тайтлов, M
   прочитанных глав, K закладок, L логинов». Это показывает онбординг.
2. **Применение:** каждое поле `TitleState` → запись (секунды ×1000), uid
   выдаётся или берётся из `manga.json`, токены → `site_token`
   (`updated_at` = mtime файла), настройки → `setting`. Всё ложится через
   `merge`, поэтому повторный импорт безопасен.
3. Тот же конвертер принимает старый файл экспорта `mangadl-state.json`
   (кнопка «Импорт из v2» в настройках).

## 10. Отчёты о сбоях (D38)

Клиент считает ошибки `SourceError` по `(source_id, step, kind)` и
паники (panic hook в tauri) и раз в синк отправляет агрегат в
`/v1/reports`. Ни токенов, ни URL, ни текста ответов сайтов там нет. При
`setting reports = false` ничего не шлётся. Сервер хранит 30 дней.

## 11. IPC-команды S1 (для S2)

| Команда | Что делает |
| --- | --- |
| `auth_status` | `{signed_in, user?, nick?, server, last_sync?, pending}` |
| `auth_login` | весь сценарий раздела 7; событие `auth://done` |
| `auth_cancel` / `auth_logout` | отмена входа / выход (раздел 5) |
| `set_nick` | `PUT /v1/me/nick`, ошибки по-человечески |
| `sync_now` | внеочередной синк; событие `sync://done {pulled, pushed, error?}` |
| `import_v2_scan` / `import_v2_apply` | раздел 9 |
| `history_push` / `history_list` | запись и чтение `search` и `recent` |
| `settings_get` / `settings_patch` | синхронизируемые настройки |

`state_get`/`state_patch`/`remove_bookmark` сохраняют формы, но работают с
БД аккаунта (`remove_bookmark` пишет tombstone). `list_tokens`/
`save_token`/`clear_token` тоже: личный токен → запись `site_token`.
`tokens_export_blob`/`tokens_import_blob` и `state_export`/`state_import`
удаляются (D21). Без входа все команды, кроме `auth_*`, отвечают ошибкой
`not_signed_in`.

**Триггеры синка (D16):** локальное изменение (дебаунс 2 с), старт,
фокус окна, таймер 2 мин. Ошибка сети — экспоненциальная пауза до 5 мин,
outbox копится.

**Окно входа на сайты (D34):** `token_capture` переходит с
`cfg(all(feature="devtools", desktop))` на `cfg(desktop)`. Команды
`open_login`/`login_sources` попадают в релиз.

## 12. Сервер: схема и эксплуатация

```sql
users(id TEXT PK, google_sub TEXT UNIQUE, email TEXT, nick TEXT, nick_lower TEXT UNIQUE,
      created_at INT, seq INT DEFAULT 0)
allowed_emails(email TEXT PK)
devices(id TEXT PK, user_id, name, platform, app_version, created_at, last_seen)
sessions(token_hash BLOB PK, device_id, user_id, expires_at)
records(user_id, kind, scope, key, value BLOB, updated_at INT, device TEXT, seq INT,
        PRIMARY KEY(user_id, kind, scope, key))       -- + INDEX(user_id, seq)
aliases(user_id, from_uid, to_uid, PRIMARY KEY(user_id, from_uid))
master(source_id TEXT PK, from_user TEXT)
reports(user_id, day INT, app_version, source_id, step, kind, count,
        PRIMARY KEY(user_id, day, app_version, source_id, step, kind))
```

**CLI** (на сервере работает прямо с БД, без HTTP):

```text
mangadl-server serve                      # конфиг из ENV
mangadl-server admin allow <email> | deny <email>
mangadl-server admin users                # ник, email, устройства, последний визит
mangadl-server admin revoke <device_id> | revoke-user <ник>
mangadl-server admin delete-user <ник>    # D21: удаление только админом
mangadl-server admin master <source> --from <ник> | master-rm <source>
mangadl-server admin health [--days 1]    # отчёты о сбоях по сайтам
mangadl-server admin min-client <версия>
mangadl-server backup <dir> [--keep 14]   # VACUUM INTO + ротация
```

**Конфиг (ENV):** `MANGADL_DB`, `MANGADL_BIND` (`127.0.0.1:8787`),
`MANGADL_GOOGLE_CLIENT_ID`, `MANGADL_TOKEN_KEY` (32 байта, base64),
`MANGADL_MIN_CLIENT`. Без ключа или client_id сервер не стартует и
объясняет, чего не хватает.

**Деплой:** статический бинарь (`x86_64-unknown-linux-musl`) + systemd
unit + Caddy (автоматический HTTPS) перед ним; бэкап — systemd timer
`backup` в 04:00, опционально `rsync` на второй сервер (D21). Выбор
сервера, домен и HTTPS — после замера (Q-SRV-1). До этого всё работает
на `127.0.0.1`.

## 13. Тесты

- `mangadl-sync`: LWW (новее побеждает, ничья по `device`,
  tombstone против значения в обе стороны), прижатие будущего времени,
  проекция записей ↔ `TitleState` в обе стороны (секунды ↔ мс).
- `mangadl-server` (in-process axum + SQLite в памяти):
  - `id_token`, подписанный тестовым RSA-ключом с подменённым JWKS:
    валидный / чужой `aud` / просрочен / email не в allowlist;
  - сессия: скольжение, отзыв, logout;
  - ник: правила, уникальность без регистра, смена;
  - синк: курсор и `more`, отсутствие эха своих записей, склейка дублей и
    перенос записей по алиасу;
  - шифрование токенов: в БД нет открытого текста; мастер отдаёт текущий
    личный токен донора и только для разрешённых сайтов;
  - `426` для старой версии клиента, лимиты.
- **Сходимость:** два клиента `mangadl-account` и один сервер.
  Случайные правки с офлайн-периодами и перестановкой порядка синков
  (детерминированный seed) после финального синка обоих дают одинаковые
  записи. Отдельные сценарии: удаление закладки не возвращается; тайтл,
  скачанный на двух устройствах с разных сайтов, склеивается в один uid.
- `mangadl-account`: импорт v2 на фикстурной библиотеке (повторный
  импорт ничего не меняет), outbox переживает перезапуск, выход чистит
  папку аккаунта и не трогает `Library/`.
- `ipc_contract.rs`: формы новых команд; старые формы
  `state_get`/`state_patch` не изменились.
- Вход через Google вживую — ручная проверка на ПК (локальный сервер +
  тестовый OAuth client в режиме Testing). В CI не гоняется.
- Гейт как всегда: `cargo fmt`, `clippy -D warnings`, `cargo test
  --workspace`, плюс `cargo check -p mangadl-tauri --no-default-features`
  (память release-feature-gates).

## 14. Риски

| Риск | Что делаем |
| --- | --- |
| Часы устройства сильно отстают: его правки проигрывают | Клиент сравнивает своё время с `Date` из ответа сервера; при расхождении > 2 мин пишет в лог и добавляет смещение к `updated_at` |
| Ложная склейка двух разных тайтлов с одинаковым `norm_title` | Склейка по `norm_title` запрещена, если у тайтлов разные `manga_id` на одном сайте (раздел 4); разлепить — `admin unalias` (добавим, если случится) |
| Google меняет требования к loopback-flow | Это официальный путь для desktop-приложений; запасной — device flow |
| Утечка всего сервера раскрывает токены сайтов | Осознанный компромисс D7; ключ только в ENV, не в БД и не в бэкапе |
| Переход `state.json` → БД аккаунта ломает v2-фичи (кабинет, докачка) | `TitleState` остаётся проекцией, IPC-формы прежние, контракт-тесты |
| Конфликт `links = "sqlite3"` | Во всём workspace только rusqlite |

## 15. План реализации (крупно)

План по шагам — [plans/2026-11-29-v3-s1-plan.md](../plans/2026-11-29-v3-s1-plan.md)
(19 задач, 5 контрольных точек; `uid` в core идёт перед клиентом).

1. `mangadl-sync`: типы, `merge`, проекция `TitleState` + тесты.
2. `mangadl-server`: схема, auth, ник, синк, токены, отчёты, CLI, бэкап.
3. `mangadl-account`: БД, outbox, синк-клиент, импорт v2, тест сходимости.
4. `mangadl-core`: `uid` в `manga.json` + миграция.
5. `mangadl-tauri`: loopback-вход, keyring, IPC S1, перевод state/tokens
   на аккаунт, `token_capture` в релиз, контракт-тесты.

## 16. Уточнения при планировании (2026-11-29)

Подробно — раздел «Решения плана» в плане. Коротко:

- **Миграции сервера** — именованные шаги по модулям (`_migrations(module, name)`)
  вместо `PRAGMA user_version`: S3/S4 добавляют таблицы без конфликтов.
  Клиентская `account.db` остаётся на `user_version`.
- **Сервер = модули** (`Module`: миграции, маршруты, публичные маршруты
  без 426, фоновая задача, хук отзыва устройства); шина `Event` для SSE S3.
- **`title` сливается с объединением `sources`** (конфликт сайта — больший
  `manga_id`), иначе LWW терял бы пары для склейки дублей. Сходимость
  сохраняется.
- **Локальная правка** получает `updated_at = max(now, текущее + 1)`; время
  из патча фронта не используется.
- **«Нет эха»**: не возвращается только запись, сохранённая ровно в
  присланном виде; слитое сервером уходит назад.
- От соседей (D46–D48): 5 kind S4, `install_id`, `dev-session` только при
  `MANGADL_DEV=1`, `aud` списком (`MANGADL_GOOGLE_CLIENT_IDS`) + `nonce`,
  `MANGADL_HOME`/`MANGADL_SERVER` у клиента, одна точка хранения сессии,
  `mangadl-account` без десктоп-зависимостей, формы IPC S1 в
  `mangadl_sync::ipc` с контракт-тестом с задачи 2.
- Деплой (`deploy/`) — зона S3, не S1.
