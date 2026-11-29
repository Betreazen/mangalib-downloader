# S3-03. tracker.rs для S4, адаптеры, серверный трекер и SSE, боевой деплой

Сессия S3, ветка `v3-s3`, 2026-11-29. Ветку можно вливать в `v3` целиком:
правка `tracker.rs` (её ждёт S4), адаптеры, модули сервера `tracker` и
`events` на настоящем API S1 и `deploy/`. Сервер **задеплоен на tidewill**
и работает: `https://193-181-219-218.sslip.io`.

## 1. `mangadl-core/src/tracker.rs` (спека §6.3, договорённость с S4)

- `TrackAction { Download (по умолчанию), Notify }`: результат
  `autodl::decide` S4, своё перечисление S4 не заводит.
- `TrackOpts { action, only: Option<&(dyn Fn(&str) -> bool + Sync)> }`,
  `Default` = поведение v2. `check_title(make, lib, storage, dir, &opts)` и
  `check_all(make, lib, storage, &opts)`.
- `pending_from_hint(lib, dir, keys) -> Vec<String>`: ключи подсказки, которых
  нет на диске, канонизированы, без дублей, сайт не опрашивается.
- IPC-команда `tracker_check_now` зовёт `check_all(…, &TrackOpts::default())`:
  поведение и контракт не изменились.
- Тесты (`tests/tracker_check.rs`): `Notify` считает, но не качает; `only`
  отсекает источники (в том числе все сразу — тогда сайты не трогаются);
  `pending_from_hint` с легаси-ключом «1-2.0» и дублем.

## 2. Адаптеры

| Сайт | Что было | Причина | Что сделано |
| --- | --- | --- | --- |
| **mangabuff** | doctor: «пустой ответ» | «Наруто» нет в каталоге сайта (сняли), «Ван Пис»/«Берсерк» находятся; адаптер исправен | `doctor` при пустом ответе пробует запасной запрос «ван пис» и пишет `ok (… по «ван пис»)` (`devtools::doctor_probe` + тест) |
| **hentailib** | test-all: pages → HTTP 404 | без действующего токена главы 404 (SITES.md). Все JWT *Lib на ПК истекли 20.08.2026, поэтому 404 был и «с токеном» | 404 на `/chapter` у hentailib → `AuthRequired` «нужен действующий токен» (`liblib::chapter_404_to_auth` + тест). Нужен свежий вход (окно логина) или мастер-токен на сервере (D32) |
| **comx** | search → HTTP 404 | с 2026-11 анонимный запрос уводит редиректом на JS-заглушку `/_c?t=…` (404). Это анти-бот, обычным HTTP не проходится | `http.rs`: при неретраябельном статусе после редиректа текст «HTTP 404 (редирект на /_c)», префикс «HTTP NNN» сохранён. comx такую ошибку превращает в `AuthRequired` «войдите на сайт в окне входа» (тесты в обоих). Решатель заглушки **не пишем**: это обход защиты сайта. Рабочий путь — сессия из окна входа (реальный браузер) |
| **inkstory** | DNS не резолвится | `api.inkstory.net` снят с DNS, сайт закрыт Anubis (proof-of-work) — описано в SITES.md с 2026-11 | Кода не меняли. Сайт мёртв для HTTP-клиента; варианты: удалить из реестра или держать как есть (из «поиска по всем» он уже исключён). **Решение за оркестратором**, по умолчанию оставляю как есть |

Для серверного трекера: comx и hentailib без токена дают `AuthRequired` →
«сбой цели», сайт не помечается `down`; inkstory — «сбой цели» (сеть).

## 3. `deploy/` (спека §7)

Файлы и порядок — `deploy/README.md`. Ключевое:

- `build-linux.sh` — musl-сборка в Docker `rust:1-alpine`, проверена на
  `mangadl-cli` (static-pie, 20 МБ), бинарь прогнал `doctor` на tidewill.
- `install.sh` (sudo, на сервере): пользователь `mangadl`, `/opt/mangadl`,
  `/etc/mangadl/server.env` (шаблон без секретов, 0640), юниты сервиса и
  бэкап-таймера, `mdl-admin`; блок Caddy между маркерами — validate от
  пользователя rustcraft-web → бэкап → запись → `systemctl restart
  rustcraft-web` (reload невозможен: `admin off`, нет ExecReload) → curl
  rustcraft-mc.games, при падении соседа — автооткат. Caddy трогается только
  при изменении блока.
- `rollback.sh` (`--bin`, без флага, `--purge`), `deploy.sh` с ПК, LF
  зафиксирован `deploy/.gitattributes`.

### Что сделано на tidewill (журнал sudo-действий)

| Время (UTC) | Действие | Откат |
| --- | --- | --- |
| 17:32:59 | бэкап `/etc/rustcraft-web/Caddyfile.bak-mangadl-20261129-173259` | — |
| 17:32:59 | вставлен блок `193-181-219-218.sslip.io { reverse_proxy 127.0.0.1:8788 }` между маркерами | `sudo sh ~/mangadl-deploy/rollback.sh` или вернуть бэкап |
| 17:33:01 | `systemctl restart rustcraft-web`; rustcraft-mc.games → 200 | то же |
| 17:33:38, 17:33:59 | повторный `install.sh caddy` → «без изменений», Caddy не трогался | — |

Userspace: health-заглушка `python3 -m http.server 8788 --bind 127.0.0.1`
(каталог `~/mangadl-probe/stub`, процесс пользователя tidewill_main) — для
проверки TLS. Итог: сертификат Let's Encrypt (YE2, до 2027-02-27),
`https://193-181-219-218.sslip.io/v1/health` → 200, HTTP → HTTPS 308.
Заглушку при боевом деплое остановил `deploy.sh` (раздел 5).

## 4. Модули сервера (спека §4–5)

- **`events.rs`** — `GET /v1/events`, встроен в `modules()`. `hello {seq}`,
  `records {seq, device}` (без эха своему устройству и чужим пользователям),
  `resync` на Lagged, heartbeat `: ping` 25 с, проверка живых сессий
  устройства раз в 60 с. Тесты `tests/events.rs` (4): hello и фильтры,
  heartbeat, закрытие после отзыва, 401 без сессии.
- **`tracker/`** — `mod.rs` (модуль, ENV, фоновая задача, `/v1/tracker/status`,
  `admin_report`), `schedule.rs` (чистые функции: классификация ошибок,
  машина здоровья, джиттер, новые ключи), `targets.rs` (подписки из записей,
  цели, tombstones и базовые записи, токен: мастер → личный подписчика),
  `poll.rs` (тик: очереди по сайтам параллельно, пауза между вызовами,
  запись через `sync::store::write_as_server`). Встроен в `modules()`
  после `sync` (нужна таблица `records`). `admin tracker` — в `main.rs`.
- Таблицам добавлен `down_ms` (длина простоя для удвоения) — спека §3.2
  обновлена.
- Тесты `tests/tracker.rs` (6): дедуп (3 подписчика — 1 вызов), базовая
  запись → `new=["1-3"]` → пропажа главы не пишет; отписка → tombstone,
  поздний подписчик получает базовую запись без опроса, цель удаляется;
  3 × 429 → down 6 ч → одна проба → 12 ч → ожил → ok; мостовой сайт →
  client; токен подписчика; статус/401/`admin_report`. Юнит-тесты
  `schedule.rs` (5).
- **Симулятор** `tests/tracker_sim.rs` (виртуальное время, 24 ч, 50
  пользователей × 100 tracked из пула 400 на 6 сайтах): 335 целей, 5000
  подписок, 3344 вызова сайтов (дедуп), минимальный зазор вызовов сайта
  **1 с**, в среднем **11.74** опроса цели в сутки (8–16 у каждой), новая
  глава дошла до каждого подписчика; бунтарь — 3 вызова до простоя + 1 проба,
  простой ≥ 6 ч; мостовой — 1 вызов за сутки. 54 с в debug.
- Нюанс LWW: `write_as_server` прогоняет записи через `merge`, при равном
  `updated_at` от того же «server» запись не применяется. В бою время
  разное; тесты двигают часы явно.

## 5. Боевой деплой на tidewill

| Время (UTC) | Действие (sudo, журнал `/var/log/mangadl-deploy.log`) |
| --- | --- |
| 19:17:01 | `useradd mangadl` (system, nologin, home `/var/lib/mangadl`) |
| 19:17:02 | `/opt/mangadl/mangadl-server` (musl static, 19 МБ), `/usr/local/bin/mdl-admin` |
| 19:17:02 | `/etc/mangadl/server.env` (0600 root): `MANGADL_TOKEN_KEY` сгенерирован на сервере, `MANGADL_GOOGLE_CLIENT_IDS` из `google-oauth-desktop.json` (значения нигде не печатались) |
| 19:17:02 | юниты `mangadl-server.service`, `mangadl-backup.{service,timer}` (enable), старт |
| 19:17:03 | health ok; Caddy «без изменений» (блок с 17:33) |
| 19:17 | allowlist: 1 адрес из `allowlist.txt` (по stdin) |
| 19:19:44 | повторный деплой: юнит с `NO_COLOR=1`, рестарт сервиса, Caddy не трогался |

Health-заглушка (python, userspace) остановлена. Проверено снаружи:
`/v1/health` → `{"version":"0.1.0","min_client":"0.0.0"}`,
`/v1/tracker/status` → 200, **SSE через Caddy**: `hello` сразу, `: ping`
на 25-й секунде — буферизации нет. Для этого заводилась временная
dev-сессия `s3-probe@example.invalid` (`MANGADL_DEV=1` только на эту
команду) — пользователь удалён (`delete-user`), адрес убран из allowlist,
`admin users` его не показывает. Таймер бэкапа — 04:15 UTC ± 20 мин.
rustcraft-mc.games → 200. Откат: `sudo sh ~/mangadl-deploy/rollback.sh`
(`--bin` — прежний бинарь, `--purge` — с данными).

## 6. Гейт

```text
cargo fmt --all --check                                   — ok
cargo clippy --workspace --all-targets -- -D warnings     — ok
cargo test --workspace                                    — ok: 281 passed, 0 failed (29 бинарей)
cargo check -p mangadl-tauri --no-default-features        — ok
```

CARGO_BUILD_JOBS=4. Между прогонами — `cargo test -p mangadl-server` (59 тестов, симулятор 54 с).

## Дальше

Клиентская часть S3 (`mangadl-account/src/events.rs` — приёмник SSE,
`tracker_hints.rs` — подсказки) ждёт крейт `mangadl-account` от S1 (S1-04).
Пока — итоги фонового doctor в S3-01 и мелочи деплоя.

## Вопросы оркестратору

1. inkstory: удалить из реестра или оставить (по умолчанию оставляю)?
2. Нужен свежий токен hentailib (и вообще *Lib: все истекли 20.08) — для
   ручных прогонов и будущего мастер-токена.
