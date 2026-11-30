# S1: ручной прогон синка против локального сервера

Проверяет, что два клиента `mangadl-account` сходятся через настоящий
`mangadl-server` на `127.0.0.1:8787`, без Google: сессии выдаёт
`admin dev-session`. Данные пользователя не трогаются: БД сервера и
аккаунты лежат во временных папках.

PowerShell, из `mangadl/`:

```powershell
$env:CARGO_BUILD_JOBS = 6
$d = "$env:TEMP\mdl-s1"; New-Item -ItemType Directory -Force $d | Out-Null
$env:MANGADL_DB = "$d\mangadl.db"
$env:MANGADL_GOOGLE_CLIENT_IDS = "local-test"      # Google не нужен
$env:MANGADL_TOKEN_KEY = cargo run -q -p mangadl-server -- admin gen-key
$env:MANGADL_DEV = "1"                              # разрешает dev-session
$env:MANGADL_RATE_PER_MIN = "100000"                # симулятор шлёт синки потоком

# 1. Сервер — в отдельном окне (те же переменные окружения):
cargo run -p mangadl-server -- serve

# 2. Две сессии одного пользователя (печатается только токен):
$a = cargo run -q -p mangadl-server -- admin dev-session me@example.com --device sim-a
$b = cargo run -q -p mangadl-server -- admin dev-session me@example.com --device sim-b

# 3. Прогон: ожидается «сошлось: …» и код 0. Разные --seed — разные сценарии.
cargo run -q -p mangadl-cli -- sim --server http://127.0.0.1:8787 --session-a $a --session-b $b --seed 42 --steps 500

# 4. Что видит сервер:
cargo run -q -p mangadl-server -- admin users

# 5. Убрать за собой (сначала остановить сервер Ctrl+C):
Remove-Item -Recurse $d
```

Аккаунты симулятора лежат в `%TEMP%\mangadl-sim-<seed>-<pid>\{a,b}`; путь
печатается в итоге прогона.

## Приложение без Google (автоматически, стенд E2E)

Два настоящих `.exe` и локальный сервер, вход через `dev-session`:
сценарий `tools/e2e/scenarios/s1-sync.mjs`.

```powershell
cargo build -p mangadl-server
node tools/e2e/build.mjs
node tools/e2e/run.mjs s1-sync --port 9221
```

Он проверяет: вход восстанавливается из сессии, импорт v2, прогресс с A
виден на B, тайтлы в разных папках с общей парой сайта склеиваются в один
uid (в `manga.json` B переписывается uid), настройки и история приходят из
аккаунта, удалённая закладка не возвращается, выход чистит папку аккаунта
и не трогает `Library/`.

## Приёмка на tidewill (финальная, делает пользователь)

Сервер уже работает: `https://193-181-219-218.sslip.io` (D52), ваш email в
allowlist. Нужен только `.exe` и браузер, вход за вас никто не делает.

1. Собрать `.exe` (один раз, из `mangadl/`): `node tools/e2e/build.mjs`
   → `target\e2e\mangadl-tauri.exe`.
2. Запустить: `.\scripts\s1-acceptance.ps1`. Скрипт сам берёт Client ID и
   secret из `%USERPROFILE%\.mangadl-secrets\google-oauth-desktop.json`
   (только в окружение процесса), ставит `MANGADL_SERVER` на tidewill,
   проверяет `/v1/health` и открывает приложение. Данные лягут во
   временную папку `%TEMP%\mangadl-acceptance`. С ключом `-RealProfile`
   данные пойдут в обычный профиль, а сессия — в Credential Manager.
3. В окне приложения нажать F12 → Console и выполнить по очереди:

   ```js
   const { invoke } = window.__TAURI_INTERNALS__;
   await invoke("auth_status");   // signed_in: false, server: https://193-181-219-218.sslip.io
   await invoke("auth_login");    // откроется браузер
   ```

   Пока React-фронт S2 не влит, кнопки входа в окне нет: вход идёт этой
   командой. После слияния S2 то же самое делает кнопка «Войти через
   Google» на экране онбординга.
4. В браузере выбрать свой Google-аккаунт. Должна открыться страница
   «Вход выполнен. Можно вернуться в MangaDL».
5. Вернуться в окно и выполнить:

   ```js
   await invoke("auth_status");                    // signed_in: true, email: ваш, nick: null
   await invoke("nick_check", { nick: "Луффи" });  // { available: true, error: null }
   await invoke("set_nick", { nick: "Луффи" });    // "Луффи"
   await invoke("sync_now");
   await invoke("auth_status");                    // last_sync — свежее время, pending: 0
   ```

6. **Трей** (стенд проверяет его только на devtools-сборке, D59, поэтому в
   релизе — глазами):
   - крестик окна → окно скрылось, значок MangaDL остался в трее, один раз
     пришло уведомление «MangaDL работает в трее»;
   - меню значка → «Открыть MangaDL» → окно вернулось на том же экране;
   - окно снова в трей, затем ярлык MangaDL ещё раз → второй копии нет,
     открылось то же окно;
   - меню значка → «Выход» → процесс завершился (в Диспетчере задач
     `MangaDL` нет). Если в этот момент идёт скачка, сначала вопрос
     «Идёт скачка — выйти?».

Если `auth_status` после браузера всё ещё `signed_in: false`, причина —
строка «вход через Google не удался» в `%TEMP%\mangadl-acceptance\mangadl.log`
(при `-RealProfile` — в `%TEMP%\mangadl.log`):

| Видно | Что значит |
| --- | --- |
| `auth_login` → ошибка «сборка без MANGADL_GOOGLE_CLIENT_ID» | ID нет ни в env, ни в сборке: `auth_status.google_configured=false`; релиз собирать `scripts/release.ps1` (вшивает ID и сервер), иначе запускать скриптом |
| в браузере ошибка Google `redirect_uri_mismatch` / `invalid_client` | OAuth-клиент не типа «Desktop app» |
| в логе «аккаунт не допущен — напишите администратору» | email не в allowlist сервера |
| в логе «не удалось проверить вход через Google» | на сервере в `MANGADL_GOOGLE_CLIENT_IDS` нет Client ID этого клиента |
| в логе «время входа истекло (5 минут)» | браузер не вернулся на 127.0.0.1 (закрыт, другой профиль) |
| `auth_status.last_sync` не меняется | нет связи с tidewill (`sync://done` с `offline`) |

## Живой вход через Google на локальном сервере (для разработки)

Нужен OAuth client «Desktop app» (секрет лежит вне репозитория:
`%USERPROFILE%\.mangadl-secrets\google-oauth-desktop.json`, поля
`installed.client_id` / `installed.client_secret`) и свой email в allowlist.

```powershell
$j = Get-Content "$env:USERPROFILE\.mangadl-secrets\google-oauth-desktop.json" | ConvertFrom-Json
$d = "$env:TEMP\mdl-live"; New-Item -ItemType Directory -Force $d | Out-Null
# Сервер (отдельное окно):
$env:MANGADL_DB = "$d\mangadl.db"
$env:MANGADL_GOOGLE_CLIENT_IDS = $j.installed.client_id
$env:MANGADL_TOKEN_KEY = cargo run -q -p mangadl-server -- admin gen-key
cargo run -q -p mangadl-server -- admin allow <ваш-email>
cargo run -p mangadl-server -- serve
# Приложение (другое окно; данные — во временной папке, не в профиле):
$env:MANGADL_HOME = "$d\app"
$env:MANGADL_SERVER = "http://127.0.0.1:8787"
$env:MANGADL_GOOGLE_CLIENT_ID = $j.installed.client_id
$env:MANGADL_GOOGLE_CLIENT_SECRET = $j.installed.client_secret
node tools/e2e/build.mjs; & .\target\e2e\mangadl-tauri.exe
```

В окне приложения — DevTools (F12), консоль:

```js
const { invoke } = window.__TAURI_INTERNALS__;
await invoke("auth_login");             // откроется браузер → выбрать аккаунт Google
// браузер покажет «Вход выполнен. Можно вернуться в MangaDL»
await invoke("auth_status");            // signed_in: true, nick: null
await invoke("set_nick", { nick: "Луффи" });
await invoke("auth_status");            // nick: "Луффи"
```

Ожидается: браузер открылся сам, после выбора аккаунта — страница «Можно
вернуться», `auth_status.signed_in = true`. Чужой email (не в allowlist) →
событие `auth://done` с ошибкой «аккаунт не допущен — напишите
администратору». После проверки: Ctrl+C у сервера, `Remove-Item -Recurse $d`.

Под `MANGADL_HOME` сессия хранится файлом в папке аккаунта. Чтобы проверить
Windows Credential Manager (запись `MangaDL`, имя `<server>/<user_id>`),
запустите приложение без `MANGADL_HOME`. Тогда данные лягут в обычный
профиль приложения.
