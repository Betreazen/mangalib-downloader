# E2E-стенд MangaDL.exe

Запускает настоящий `.exe` с вшитым фронтом, подключается к его WebView2
по CDP через Playwright и прогоняет сценарии-журналы: шаги, скриншоты,
консоль, отчёт. Каждая сессия гоняет свой экземпляр параллельно (свой
CDP-порт и своя папка данных).

## Быстрый старт

```bash
cd mangadl
npm --prefix tools/e2e ci
node tools/e2e/build.mjs        # ui/dist → exe с вшитым фронтом → target/e2e/
node tools/e2e/run.mjs smoke --port 9225                    # свой порт, см. таблицу
```

Отчёт с картинками лежит в `tools/e2e/out/<сценарий>-<время>/report.md`,
рядом `journal.json` и PNG по шагам. Код выхода 0 = OK, 1 = провал.

`build.mjs` собирает фронт, делает `touch lib.rs`, запускает `cargo build
--features tauri/custom-protocol` (с `--release`, если передать) и кладёт
копию exe в `target/e2e/`. Копия нужна, потому что гейт `cargo test`
перелинковывает `target/debug/mangadl-tauri.exe` без фичи, и такой exe
грузит фронт с vite (ERR_CONNECTION_REFUSED). Если подсунуть стенду такой
exe, он сам скажет, что тот собран без `tauri/custom-protocol`.

## Опции `run.mjs`

| Опция | По умолчанию | Что делает |
| --- | --- | --- |
| `<сценарий>` | — | имя из `scenarios/` или путь к своему `.mjs` |
| `--port N` | `9225` (env `MANGADL_E2E_CDP_PORT`) | CDP-порт первого экземпляра |
| `--bin путь` | `target/e2e/mangadl-tauri.exe` (env `MANGADL_E2E_BIN`) | какой exe гонять |
| `--android` | выкл | гонять на эмуляторе AVD (раздел «Android»), порт по умолчанию 9325 |
| `--apk путь` | `target/e2e/mangadl-x86_64.apk` | какой APK ставить; `--no-install` — не ставить |
| `--avd имя` / `--serial emulator-N` | `mangadl` / первый запущенный | какой эмулятор |
| `--live` | выкл | настоящие сайты вместо mock (сеть, медленно, нестабильно) |
| `--keep` | выкл | не удалять папки данных экземпляров (при провале они остаются всегда) |
| `--out папка` | `tools/e2e/out/…` | куда писать отчёт |

CDP-порты сессий (из ORCHESTRATION.md): S1 9221, S2 9222, S3 9223,
S4 9224, S5 9225. Второе устройство получает порт + 1000.

## Как устроена изоляция

Стенд задаёт экземпляру env, а приложение уводит все свои папки во
временную `%TEMP%/mangadl-e2e-<порт>-XXXX`:

| env | Куда уходит |
| --- | --- |
| `MANGADL_HOME=<home>` | `tokens.json` → `<home>/config`, кэш топа → `<home>/app-data`, вывод по умолчанию → `<home>/MangaDL` (там `Library/`), лог → `<home>/mangadl.log` |
| `WEBVIEW2_USER_DATA_FOLDER=<home>/webview2` | профиль WebView2: localStorage настроек, кэш, куки |
| `WEBVIEW2_ADDITIONAL_BROWSER_ARGUMENTS=--remote-debugging-port=N` | CDP для Playwright |
| `MANGADL_E2E_MOCK=<url>` | реестр источников = один `mock` (`sources/mock.rs`), на настоящие сайты приложение не ходит |

stderr экземпляра пишется в `<home>/stderr.log`. `RUST_LOG` пробрасывается.

**Важно для новых папок данных.** Если ваш код (S1: БД аккаунта, S4:
инвентарь и т.п.) заводит новую папку, берите корень из
`mangadl_core::tokens::home_override()`, когда он задан. Иначе тесты
полезут в настоящий профиль пользователя.

## Почему CDP, а не tauri-driver

WebView2 — это Chromium. Microsoft документирует для него автоматизацию
через Playwright по CDP (`connectOverCDP`) и env
`WEBVIEW2_ADDITIONAL_BROWSER_ARGUMENTS`. Нужен только `playwright-core`
(браузер не качается). tauri-driver тянет `msedgedriver` строго под версию
WebView2 и ещё один процесс. Он ломается при каждом автообновлении Edge и
не даёт консоль и сеть так же просто.

## Писать свой сценарий

`scenarios/<имя>.mjs` экспортирует по умолчанию async-функцию:

```js
export default async function ({ launch, install, deviceSim, journal, mock, live, android }) {
  const app = await launch();                    // экземпляр 1 (порт --port)
  await journal.step("Открыть настройки", async () => {
    await app.page.locator("nav.top").getByRole("button", { name: /Настройки/ }).click();
    await app.waitText("Папка");
  });
  const boot = await journal.step("IPC напрямую", () => app.invoke("app_bootstrap"));
}
```

- `launch({ device, env, args, home })` — запустить экземпляр. `device: 2`
  означает второе устройство: порт + 1000 и своя папка. `env` передаёт
  экземпляру свои переменные (например, адрес локального `mangadl-server`).
  `args` — аргументы exe, например `["--mode", "site-test"]`.
- `journal.step(title, fn, { app, shot })` — шаг журнала. После шага
  снимается скриншот `app` (по умолчанию первого экземпляра). Если шаг
  бросил исключение, сценарий падает, но скриншот и ошибка попадают в отчёт.
- `App`: `page` — Playwright `Page`, на нём доступен весь API Playwright.
  Плюс `invoke(cmd, args)`, `waitText`, `click(имя кнопки | "css=…")`,
  `fill`, `screenshot`, а также `console`, `errors` и `outputRoot`.
- `mock` — `{ url, hits }` mock-сайта. `hits` — журнал запросов, удобно
  проверять, что приложение реально сходило за главами. Свой каталог
  можно поднять через `startMockServer({ catalog })` из
  `lib/mock-server.mjs`. Формат каталога — `DEFAULT_CATALOG`; у главы
  есть флаги `locked` (402) и `unreleased` (425).

Кнопки ищите по роли и тексту, а не по CSS-классам: при переходе на React
(S2) классы сменятся, а подписи по UI-SPEC останутся.

- `install(setup)` — тихая установка E2E-сборки (раздел «Установщик»),
  в конце прогона удаляется сама. → `{ dir, exe, uninstall() }`.
- `deviceSim(opts)` — второе устройство без GUI (раздел «device-sim»),
  в конце закрывается само.
- `android` — прогон идёт на эмуляторе; `app.platform` = `"windows"` |
  `"android"`, у Android `app.home` и `app.outputRoot` = `null`
  (папку вывода берите из `invoke("default_output_dir")`).

Проверки самого стенда: `npm --prefix tools/e2e test` (контракт
device-sim на заглушке, читалка базы уведомлений).

## Готовые сценарии

| Сценарий | Что проверяет | Где |
| --- | --- | --- |
| `smoke` | поиск → тайтл → скачка → библиотека → читалка | ПК и `--android` |
| `v2-regression` | повторная скачка (skip-existing), закладка и прогресс в state.json, настройки после перезапуска, «Продолжить» | ПК |
| `install` | тихая установка E2E-сборки → запуск → удаление без следов | ПК (нужен `build.mjs --installer`) |
| `server-smoke` | локальный mangadl-server: health, dev-сессия, `/v1/me`, 401 | без GUI (нужен `cargo build -p mangadl-server`) |
| `plugin` | мобильный плагин: insets, open_url, сессия в Keystore, проба входа Google, foreground-service | `--android` (на ПК — заглушки) |
| `storage` | без «Доступа ко всем файлам» — папка внутри приложения; с ним — `/storage/emulated/0/MangaDL`, скачка видна снаружи | `--android` |
| `download-bg` | 40 глав, приложение свёрнуто (HOME): сервис на переднем плане, итоговое уведомление, все главы на диске | `--android` |
| `tray` (S4) | трей, подсказка, крестик → трей, «Открыть», второй запуск, автозапуск, трей выкл. → выход | ПК, `--port 9224` |
| `notify` (S4) | тост доходит до Windows (по базе уведомлений) | только установленная сборка, через `installed-e2e.ps1` |
| `updater`, `updater-badsig` (S4) | 0.0.1 ставит 0.0.2; битая подпись — отказ | через `installed-e2e.ps1` |

`installed-e2e.ps1` (S4, общий стенд): собирает две E2E-версии с временным
ключом подписи (`scripts/release.ps1`), тихо ставит 0.0.1 во временную папку,
гоняет `notify`, `updater-badsig`, `updater` против `lib/serve-releases.mjs` на
8789, проверяет версию и удаляет установку. Долго (две release-сборки):
`pwsh -NoProfile -File tools/e2e/installed-e2e.ps1`.

**Трей и закрытие.** Крестик уводит в трей (S4), поэтому `App.close()` на ПК
сначала выключает трей (`tray_set`), потом мягко закрывает окно, через 5 с —
жёстко. Single-instance под `MANGADL_HOME` выключен (несколько «устройств»),
`tray` включает его через `MANGADL_SINGLE_INSTANCE=1`. `app.proc` — процесс exe
(`exitCode`, `spawnfile`) для таких сценариев.
| `tracker` | серверный трекер S3 против mock-сайта: tracked через `/v1/sync` → базовая запись → новая глава → SSE `records` → пулл `new` → статус и `admin tracker` | без GUI, порт 8788 (нужен `cargo build -p mangadl-server`) |
| `tracker-gui` | S3 сквозной: .exe + локальный сервер + mock-сайт — tracked через импорт v2 и синк → новая глава на сайте → серверный трекер → SSE → приложение само синкается → `tracker://hints` в WebView | ПК, порт сервера 8788, другой сессии — `MANGADL_E2E_SERVER_PORT` (нужны `cargo build -p mangadl-server` и `build.mjs`) |

## Локальный mangadl-server (для S1/S3/S4)

```js
export default async function ({ server, launch, journal }) {
  const srv = await server();                         // порт 8790, БД во %TEMP%, MANGADL_DEV=1
  const token = await srv.devSession("me@example.com", "pc-1");   // allow + admin dev-session
  const pc = await launch({ env: { MANGADL_SERVER: srv.url } });
  const pc2 = await launch({ device: 2, env: { MANGADL_SERVER: srv.url } });
}
```

`lib/server.mjs`: `startServer({ port, bin, dir, env })` поднимает
`mangadl-server serve` с временной БД, тестовым client_id, случайным
`MANGADL_TOKEN_KEY` и большим лимитом запросов и ждёт `/v1/health`.
`srv.admin(...args)` вызывает любую admin-команду, `srv.devSession`
выдаёт сессию без Google. Бинарь берётся из `target/debug/mangadl-server.exe`
(env `MANGADL_E2E_SERVER`). Порт по умолчанию — 8790 (S5), у каждой
сессии свой (ORCHESTRATION.md).

## Установщик и уведомления (для S4)

```bash
node tools/e2e/build.mjs --installer [--version 0.0.2]   # → target/e2e/MangaDL-E2E-<версия>-setup.exe
node tools/e2e/run.mjs install                           # поставить → запустить → удалить
```

- Сборка идёт с патчем конфига `e2e.conf.json`: `identifier
  dev.mangadl.app.e2e`, `productName "MangaDL E2E"`. У неё своя папка
  данных, свой AUMID, своя запись «Программы и компоненты» и свой ключ
  автозапуска, поэтому настоящая установка не задевается. `--version`
  нужен для двух сборок под тест updater.
- `lib/installer.mjs`: `installApp(setup)` — `/S /D=<tmp>`;
  `uninstallApp(dir)` — `uninstall.exe /S _?=<dir>` (синхронно) и
  удаление папки; `isRegistered()` — есть ли запись в HKCU Uninstall.
- `lib/toasts.mjs`: `readToasts({ aumid, since, text })` и
  `waitToast(...)` читают `%LOCALAPPDATA%MicrosoftWindowsNotificationswpndatabase.db`
  (`node:sqlite`, только чтение). Тосты обработчика
  `dev.mangadl.app.e2e` появляются, только если установленный ярлык несёт
  AUMID, то есть проверять их нужно на установленной сборке (S4 § 7).

## device-sim (для S4)

Бинарь пишет S4 (§ 11.3) поверх клиента синка S1. Стенд закрепляет
контракт запуска (`lib/device-sim.mjs`, тест на заглушке):

```text
device-sim --server <url> --name <имя> --library <папка> [--session <токен>] <команда> [арг…]
  разовые команды (login-dev, push-inventory, send, status): ОДИН JSON в stdout, код 0;
    ошибка — код ≠ 0, текст в stderr; login-dev отдаёт {"session": …}
  serve [флаги]: до kill, по строке JSON на событие в stdout
```

```js
const phone = deviceSim({ server: "http://127.0.0.1:8789", name: "Телефон (сим)" });
await phone.run("login-dev");                  // сессия запоминается для следующих команд
phone.serve("--exec", "fake");
await phone.waitEvent((e) => e.event === "command" && e.state === "done");
```

Бинарь по умолчанию — `target/debug/device-sim.exe` (env
`MANGADL_E2E_DEVICE_SIM`). Если S4 выберет другой формат вывода,
правится только `lib/device-sim.mjs`.

## Android (эмулятор)

```bash
node tools/e2e/build-android.mjs                 # APK x86_64 с devtools → target/e2e/mangadl-x86_64.apk
node tools/e2e/run.mjs smoke --android           # тот же смоук на эмуляторе AVD mangadl
```

Что делает `--android` (`lib/android.mjs`):
1. берёт запущенный эмулятор или поднимает `emulator -avd mangadl
   -no-window` и гасит его в конце. **Работает только с `emulator-*`**:
   подключённые телефоны не трогаются;
2. `adb install -r`, `pm clear` (чистые данные на каждый прогон);
3. `adb reverse` на порт mock-сайта, после чего `127.0.0.1` внутри
   эмулятора ведёт на ПК;
4. пишет `e2e.env` через `run-as` в dataDir приложения. Env в процесс
   Android-приложения не передать, поэтому devtools-сборка читает этот файл
   на старте (`lib.rs`, Android-ветка `setup`);
5. запускает приложение, ищет сокет `webview_devtools_remote_<pid>` и
   делает `adb forward` на CDP-порт, дальше тот же `connectOverCDP` и тот
   же `App`.

**Сеть эмулятора.** Mock доступен через `adb reverse` (127.0.0.1 в эмуляторе =
ПК). `10.0.2.2` (NAT эмулятора) не используем: эмулятор, запущенный из
окружения с `HTTP_PROXY` (VPN-прокси этого ПК), гонит весь TCP гостя через
прокси, и `10.0.2.2` до ПК не доходит.

APK собирается `scripts/android-apk.sh` с `EXTRA_FEATURES=devtools,tauri/devtools`
(e2e.env и отладка WebView в release-профиле), свой `CARGO_TARGET_DIR=C:/mdlt-e2e`.

## Задел

- **Два устройства.** `launch()` и `launch({ device: 2 })` с одним
  сервером дают синк, вход и удалённую скачку между «ПК»; третьим может
  быть `deviceSim` или телефон на эмуляторе.
