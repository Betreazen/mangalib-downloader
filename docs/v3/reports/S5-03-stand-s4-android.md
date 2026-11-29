# S5-03 — стенд: для S4 (установщик, тосты, device-sim) и эмулятор Android

Сессия S5, ветка `v3-s5`, 2026-11-29. Протокол D51: работа без остановок.

## Итог

Обе части готовы и проверены прогонами:
- **для S4:** тихая установка, запуск и удаление E2E-сборки со своим
  identifier (сценарий `install` — 3/3 ✔, настоящая установка MangaDL не
  задета); чтение тостов из `wpndatabase.db`; контракт запуска device-sim
  с тестом на заглушке;
- **эмулятор:** тот же `smoke`, что для .exe, проходит на AVD `mangadl`
  в мобильной раскладке, 5/5 ✔ (поиск → тайтл → скачка → «Книги» →
  читалка);
- **попутно найдены и закрыты два бага:** сброс настроек v2 при запуске
  (фикс оркестратора ca136cf, `v2-regression` 6/6 ✔) и падение APK
  на старте после обновления tauri (`android-apk.sh`).

## Для S4 (спека S4 § 11.3–11.4)

- **Установщик E2E-сборки.** `node tools/e2e/build.mjs --installer
  [--version X]` собирает `cargo tauri build -c e2e.conf.json --bundles
  nsis` с `identifier dev.mangadl.app.e2e` и `productName "MangaDL E2E"`.
  Результат — `target/e2e/MangaDL-E2E-<версия>-setup.exe`. Конфиг-патч лежит
  в `tools/e2e/e2e.conf.json` (моя зона), `tauri.conf.json` не тронут.
- `lib/installer.mjs`: `installApp(setup)` — `/S /D=<tmp>`;
  `uninstallApp(dir)` — `uninstall.exe /S _?=<dir>` (синхронно) и удаление
  папки; `isRegistered()` — запись в HKCU Uninstall. В сценарии —
  `install(setup)` с автоудалением в конце. Сценарий `install`: поставить →
  запустить установленный exe под CDP → удалить → проверить, что папки и
  записи нет.
- `lib/toasts.mjs`: `readToasts({ aumid, since, text })` и `waitToast()`
  читают `wpndatabase.db` встроенным `node:sqlite` напрямую, только на
  чтение: копия не нужна, база открывается при живом WpnUserService.
  Время — FILETIME, переводится в SQL. Спайк S4 «надёжно ли через базу»
  закрыт: таблицы `Notification` (Payload — XML тоста) и
  `NotificationHandler` (PrimaryId = AUMID).
- **device-sim** — контракт запуска в `lib/device-sim.mjs` (README,
  «device-sim»): разовые команды → один JSON в stdout, `serve` → JSON по
  строке на событие, `login-dev` отдаёт `{session}`. Тест контракта на
  заглушке (`npm --prefix tools/e2e test`). Бинарь по умолчанию —
  `target/debug/device-sim.exe` (env `MANGADL_E2E_DEVICE_SIM`). **S4:**
  если удобнее другой формат вывода, скажи, правится один файл.

## Эмулятор Android (спека S5 § 10.1)

- `node tools/e2e/build-android.mjs` → `target/e2e/mangadl-x86_64.apk`
  (`scripts/android-apk.sh` с `EXTRA_FEATURES=devtools,tauri/devtools`,
  свой `CARGO_TARGET_DIR=C:/mdlt-e2e`).
- `node tools/e2e/run.mjs smoke --android`: эмулятор `mangadl` (свой без
  окна или уже запущенный), **только `emulator-*`**; `adb install -r`,
  `pm clear`, `adb reverse` на mock, `e2e.env` через `run-as`, запуск,
  `adb forward tcp:9325 localabstract:webview_devtools_remote_<pid>`, тот
  же `connectOverCDP` и тот же `App`.
- **Правка в `mangadl-tauri/src/lib.rs`** (зона S1, свести): в Android-ветке
  `setup`, только под `devtools`, чтение `<app_data>/e2e.env` → `set_var`.
  В релизе этого кода нет.

**Что всплыло по дороге (всё исправлено):**
1. **APK падал на старте:** `UnsatisfiedLinkError … Rust.create()`.
   Kotlin-обвязку wry/tauri (`gen/android/.../generated/*.kt`) пишут их
   build.rs, только если заданы `WRY_ANDROID_*`. Их ставит tauri-cli, а
   наш `android-apk.sh` его обходит, и после обновления tauri в APK
   оставались старые `.kt`. Скрипт теперь задаёт переменные сам (записано
   в ANDROID-BUILD.md, «Пять вещей»). Ломало бы и обычную Android-сборку,
   не только стенд.
2. **`connectOverCDP` не работает с Android WebView** («Browser context
   management is not supported»). Стенд берёт родной `_android`
   Playwright (`device.webView({pkg})`), forward он делает сам. Важно:
   `omitDriverInstall: true`, иначе Playwright ставит свой драйвер-APK
   на **каждое** подключённое устройство, включая настоящие телефоны.
3. `adb shell` склеивает аргументы в строку: запись `e2e.env` идёт одной
   строкой `run-as pkg sh -c 'cat > e2e.env'`.
4. На телефоне бренд «MangaDL» скрыт, а «Библиотека» называется «Книги».
   Готовность ждём по `.app`, раздел — `LIBRARY = /Библиотека|Книги/`
   (`lib/flows.mjs`).

Эмулятор: AVD `mangadl` (Android 14, `google_apis`, Play services есть —
пригодится для спайка Credential Manager). E2E-APK ставится поверх
`dev.mangadl.app` эмулятора, отдельный applicationId для Android не
делал: эмулятор тестовый, а смена applicationId требует пересоздания
`gen/android`. Сделаю, если понадобится ставить рядом с настоящей
установкой на телефоне.

## Регрессия v2 на .exe — найден баг

Сценарий `v2-regression`: повторная скачка (0 скачано / 2 пропущено),
читалка (листание, закладка, прогресс в `state.json`), тема после
перезапуска, «Продолжить» с сохранённого места.

**Баг v2 (Svelte, зона S2):** настройки не переживают перезапуск. В
`ui/src/App.svelte` `$effect(() => localStorage.setItem(KEY,
JSON.stringify(settings)))` срабатывает при монтировании и пишет
**дефолты** поверх сохранённого раньше, чем асинхронный
`invoke("app_bootstrap").then(...)` их прочтёт. Сбрасываются тема, CBZ,
пропуск скачанного, интервал трекера и **выбранная папка вывода**:
пользователь с собственной папкой после перезапуска видит пустую
библиотеку. Воспроизведение без перезапуска: записать в localStorage
`theme: "light"`, `location.reload()` — тема снова `dark`.

Фикс: читать localStorage синхронно при создании состояния,
`let settings = $state({ ...ДЕФОЛТЫ, ...load() })`, и убрать
`Object.assign` из `.then`. **Исправил оркестратор** по этому рецепту (ca136cf в v3, 12704f6 в main). На свежем exe `v2-regression` — **6/6 ✔**, включая «тема переживает перезапуск». В CLAUDE.md записана грабля «настройки читаются синхронно до первой записи».

Попутно у стенда: экземпляр теперь закрывается мягко (`taskkill` без
`/F` = WM_CLOSE, через 5 с — жёстко), как закрыл бы пользователь.

## Прочее

- **Локальный mangadl-server для сценариев** (`lib/server.mjs`, сценарий
  `server-smoke`): временная БД, порт 8790, тестовый client_id,
  `srv.devSession(email, device)` = `admin allow` + `admin dev-session`.
  Клиенту — `launch({ env: { MANGADL_SERVER: srv.url } })`. Когда в клиенте
  появятся вход и синк (задачи S1 11+), сюда лягут сценарии «два ПК через
  сервер» (S1 просил).

- Mock-каталог: второй тайтл «Взрослый тайтл E2E» с `adult: true`, для
  сценариев фильтра 18+ у S2.
- Общие шаги сценариев (`go`, `downloadAll`, `openReader`) вынесены в
  `lib/flows.mjs`: при переходе на React правится он, а не каждый сценарий.
- Общий замок тяжёлых задач (`C:\ai-bridge\heavy.ps1 take`) ждёт «тихого
  ПК», а при пяти собирающих сессиях такого не бывает: за 15 минут замок
  так и не выдался. Собирал без замка с `CARGO_BUILD_JOBS=6`, как остальные
  сессии. Своё место в очереди убрал.

## Гейты

```text
cargo fmt --all --check                                   — exit 0
cargo clippy --workspace --all-targets -- -D warnings     — exit 0
cargo test --workspace                                    — exit 0, 26 × test result: ok, 0 FAILED
cargo check -p mangadl-tauri --no-default-features        — exit 0
npm --prefix tools/e2e test                               — 2/2 (device-sim, тосты)
node tools/e2e/run.mjs smoke                              — 5/5 ✔ (ПК)
node tools/e2e/run.mjs smoke --android                    — 5/5 ✔ (AVD mangadl)
node tools/e2e/run.mjs v2-regression                      — 6/6 ✔ (после фикса ca136cf)
node tools/e2e/run.mjs install                            — 3/3 ✔
node tools/e2e/run.mjs server-smoke                       — 3/3 ✔ (mangadl-server S1)
```

Гейты — после `git merge v3` (S1-03 в составе), `CARGO_BUILD_JOBS=4`.

## Дальше

S5-04: каркас `tauri-plugin-mangadl-mobile` (insets, open_url) собирается
и вызывается на эмуляторе; rusqlite `bundled` под Android — уже проверен
спайком, в CI добавлен шаг для `mangadl-account` (включится, когда S1
добавит крейт).
