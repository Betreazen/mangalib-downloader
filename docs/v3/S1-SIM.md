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

## Живой вход через Google (приёмка пользователем)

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
