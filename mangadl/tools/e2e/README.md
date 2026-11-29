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
export default async function ({ launch, journal, mock, live }) {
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

## Задел

- **Локальный mangadl-server (S1/S3).** Поднимайте сервер в сценарии
  (порт сессии из ORCHESTRATION.md, БД во временной папке), а адрес
  передавайте через `launch({ env: { … } })`. Имя переменной задаст S1.
- **Два устройства.** `launch()` и `launch({ device: 2 })` с одним
  сервером дают синк, вход и удалённую скачку между «ПК».
- **Android (S5, далее).** Тот же журнал и `page`, только CDP идёт с
  эмулятора (`adb forward tcp:<порт> localabstract:webview_devtools_remote_<pid>`).
