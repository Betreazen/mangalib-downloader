# S1-03 — сервер целиком

Сессия S1, ветка `v3-s1`, 2026-11-29. Задачи 4–10 плана.

## Эндпоинты

| Метод | Путь | Что |
| --- | --- | --- |
| GET | `/v1/health` | `{version, min_client}`, публичный (без 426 и лимитов) |
| POST | `/v1/auth/google` | `{id_token, device:{name, platform, install_id?}, nonce?}` → `{session, user:{id, nick?}, device_id}`; 10/мин на IP |
| POST | `/v1/auth/logout` | 204; отзыв устройства через `auth::revoke_device` (сессии + хуки модулей), событие |
| GET | `/v1/me` | `{id, nick?, email}` |
| PUT | `/v1/me/nick` | `{nick}` → `{nick}` / 409 `nick_taken` / 422 `bad_nick` |
| POST | `/v1/sync` | `{cursor, push}` → `{cursor, pull, more, aliases}`; push ≤ 500 (413), pull ≤ 2000 |
| GET | `/v1/tokens/master` | `{source_id: token}` — текущий личный токен донора, только mangalib/yaoilib/hentailib/remanga |
| POST | `/v1/reports` | `{items}` → 204; агрегат по дню, хранится 30 дней |

Всё, кроме `/v1/health`: `X-MangaDL-Version` ниже минимума → 426;
60 запросов/мин на сессию (`MANGADL_RATE_PER_MIN`); тело ≤ 2 МБ.

## Что внутри

- **Вход:** RS256 по JWKS Google (кэш по `Cache-Control`), `aud` — любой из
  `MANGADL_GOOGLE_CLIENT_IDS`, `iss`, `exp`, `email_verified`, `nonce` (если
  прислан), allowlist. Пользователь по `sub`; заведённый `dev-session` по
  email получает `sub` при первом настоящем входе. `install_id` →
  то же устройство, старые сессии гасятся.
- **Синк:** `mangadl_sync::merge` на сервере, seq на пользователя, прижатие
  времени из будущего, «нет эха» только для записей, сохранённых как
  прислали. Клиентский `tracker` отбрасывается.
- **Склейка дублей:** общая пара (сайт, id) или равный `norm_title` без
  конфликта сайтов → алиас (с seq) + перенос записей; поздние записи со
  старым uid идут по алиасу.
- **site_token** в БД — AES-256-GCM (nonce на запись); по проводу открытым.
- **Для модулей S3/S4:** `sync::store::write_as_server(&st, user, records)`
  (device = "server", событие), `sync::store::get` / `merge_one`,
  `tokens::personal_token` / `tokens::master_token`, `st.cipher`.
- **CLI:** `serve`; `admin allow|deny|users|revoke|revoke-user|delete-user|master|master-rm|health|min-client|dev-session|gen-key`;
  `backup <dir> [--keep 14]` (VACUUM INTO + ротация). Место для
  `admin tracker` (S3) помечено в `src/main.rs`.

## Тесты (in-process сервер + SQLite в памяти)

`tests/skeleton.rs` 10, `auth.rs` 8 (валидный / чужой aud / просрочен /
не в allowlist / unverified / Web-aud + nonce / install_id / dev → Google /
logout / ник), `sync.rs` 6 (эхо, проигрыш, страницы 2500 → 2, 413,
прижатие, изоляция + событие, tracker), `dedup.rs` 3, `tokens_reports.rs` 5
(нет открытого текста, мастер с перелогином, отчёты + чистка, 413 по телу,
61-й запрос → 429), `admin.rs` 5 (отзыв с хуками, delete-user, min-client,
health, бэкап и его ротация, CLI backup).

## Гейт

`cargo fmt --all`, `cargo clippy -p mangadl-server -p mangadl-sync --all-targets -- -D warnings` — ok; `cargo test -p mangadl-server` — 0 упавших (2 юнит + 42 интеграционных). Полный гейт по workspace — в S1-04 (ПК перегружен соседними сборками: прогон всего workspace занимает больше 30 мин).

## Дальше

`git merge v3` (поле `adult` от S2) → `uid` в `manga.json` (задача 11) →
`mangadl-account` (12–14, код уже написан, ждёт uid) → симулятор (15) →
импорт v2 (16) → Tauri (17–19).

## Решения по ходу

- Лимит входа по IP навешан `route_layer` только на `/v1/auth/google`
  (`limits::login_limit`). Ответ 429 — в обычном формате `{error, message}`.
- `admin revoke` из CLI берёт шифр из `MANGADL_TOKEN_KEY`, иначе нулевой:
  хуки отзыва site_token не пишут.
- Отчёты при удалении пользователя не каскадятся: это агрегат без
  личных данных.
