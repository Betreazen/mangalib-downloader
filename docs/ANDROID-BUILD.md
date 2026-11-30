# Android: сборка, подпись, стенд

Статус на 2026-11-30 (v3, S5): **на эмуляторе всё закрыто** —
`regress --android` 6/6 (вход, поиск, скачка, читалка, плагин, общая папка,
фоновая скачка, мобильная вёрстка, уведомления, обновления APK). **Живой
телефон** ждёт шагов пользователя по чек-листу спеки S5 § 14 (OAuth-клиенты
Google, телефон с отладкой по USB). Спека:
`docs/superpowers/specs/2026-11-29-v3-s5-android-design.md`.

```bash
cd mangadl
./scripts/android-apk.sh                       # x86_64 (эмулятор): собрать + поставить
./scripts/android-apk.sh aarch64               # arm64 (телефон)
./scripts/android-apk.sh x86_64 build          # только собрать
PROFILE=release ./scripts/android-apk.sh …     # release-.so (~10x меньше и быстрее)
SIGN=release PROFILE=release ./scripts/android-apk.sh aarch64   # подписанный релиз (§ «Подпись»)
```

Переменные скрипта: `PROFILE` (профиль Rust, дефолт `debug`), `SIGN=release`
(релизная подпись), `EXTRA_FEATURES` (фичи крейта; стенд —
`devtools,tauri/devtools`), `NO_STRIP=1` (оставить символы для нативных
стеков), `CARGO_TARGET_DIR` (дефолт `C:/mdlt`), `MANGADL_GOOGLE_WEB_CLIENT_ID`
(вшивается в `.so` для входа Google). Эмулятор: AVD `mangadl` (Pixel 6,
Android 14, x86_64) — `emulator -avd mangadl`.

`cargo tauri android build` для повседневной работы не нужен: скрипт сам
обходит две грабли Windows (ниже), собирает `.so` прямым `cargo build`,
копирует его в `jniLibs` и зовёт Gradle.

## Что есть на телефоне (v3 as-built)

| Возможность | Где | Проверка стенда |
| --- | --- | --- |
| Мобильный плагин (Kotlin) | `crates/tauri-plugin-mangadl-mobile` | `plugin` |
| Вход Google — Credential Manager, `aud` = Web client ID | плагин `googleSignIn`, `commands_s1.rs` | `plugin` (фиктивный client ID → внятный отказ) |
| Сессия — Android Keystore, AES-GCM, бэкап выключен | плагин `session*` | `plugin` |
| Мобильная вёрстка: нижние вкладки, safe-area из плагина | `ui/` под `mob:` (≤ 700 px), `ui/src/app/insets.ts` | `mobile-audit` (412 dp) |
| Общая папка `/storage/emulated/0/MangaDL` | плагин `storage*`, `commands.rs::pick_output_dir` | `storage` |
| Фоновая скачка — foreground-service `dataSync` | плагин `DownloadService`, `mobile_service.rs` | `download-bg` (40 глав свёрнутым) |
| Уведомления: новые главы, удалённые команды, обновление; нажатие открывает экран | плагин `notify`/`takeRoute`, `pc_stubs.rs` | `phone-events` |
| Обновления APK: `latest.json` → `android-<arch>` → ссылка в браузер | `mobile_updater.rs` | `phone-events` |

Трекер работает, пока приложение открыто (Q-S5-5): при открытии и во время
скачки. Фоновой проверки при закрытом приложении в v1 нет.

## Мобильный плагин `tauri-plugin-mangadl-mobile`

Kotlin — в `android/src/main/java` крейта (`MobilePlugin.kt`,
`DownloadService.kt`); Rust-обёртки — `src/lib.rs`, на ПК они отвечают
заглушками. Два вида команд:

- **из JS** (есть в `build.rs::COMMANDS`, нужны permissions): `insets`,
  `open_url`, `storage_status`, `storage_request_all_files` и пробы стенда
  (`session_selftest`, `google_sign_in_probe`, `download_service_probe`);
- **только из Rust** (`run_mobile_plugin`, без permissions): `session*`,
  `googleSignIn`, `downloadService*`, `notify`, `takeRoute`, `openUrl`
  (через `open_browser`).

**Вызов Kotlin из Rust блокирует поток до ответа.** Не звать его с главного
потока: sync-команды Tauri выполняются на нём, и вызов зависнет. Поэтому
`notify` идёт из отдельного потока, маршрут уведомления забирается в потоке
или в async-команде, а `google_sign_in` — через `spawn_blocking`.

## Подпись

- **Debug** (по умолчанию): APK подписан `~/.android/debug.keystore`. На нём
  держится стенд: `run-as` (засев `e2e.env` и дома) и отладка WebView.
- **Release** (D62): `SIGN=release` собирает gradle-вариант Release (R8
  включён) с ключом `~/.mangadl-secrets/android-release.jks` (alias
  `mangadl`, пароль — `android-release.password` рядом; всё вне репозитория).
  Env `MANGADL_ANDROID_KEYSTORE` / `_KEY_ALIAS` / `_KEY_PASSWORD`
  переопределяет файлы. `gen/android` не в git, поэтому подпись лежит в
  `scripts/android-signing.gradle`, а скрипт подключает его в
  `app/build.gradle.kts` идемпотентно. Нет ключа — скрипт сразу выходит с
  «нет релизного ключа».
- Проверка: `apksigner verify --print-certs <apk>`; SHA-1 релизного ключа —
  `CD:F8:14:53:77:24:B2:74:C8:A6:F3:91:56:E4:37:8B:3D:D6:7B:16`, debug-ключа
  этого ПК — `95:BC:C3:A7:EE:6D:AB:EA:F6:A7:46:A8:3C:AF:82:AD:3E:AA:A2:A9`
  (оба нужны Android OAuth-клиентам Google, § 14).
- Release нельзя поставить поверх debug и наоборот (разные подписи): сначала
  `adb uninstall dev.mangadl.app`.

## Стенд E2E на эмуляторе

```bash
node tools/e2e/build-android.mjs            # APK стенда → target/e2e/mangadl-x86_64.apk
node tools/e2e/run.mjs smoke --android      # один сценарий (ставит APK, pm clear)
node tools/e2e/run.mjs plugin --android --no-install
node tools/e2e/regress.mjs --android        # smoke, plugin, storage, download-bg, mobile-audit, phone-events
```

- APK стенда: `PROFILE=release` (debug-.so раздувает APK до сотен МБ),
  `EXTRA_FEATURES=devtools,tauri/devtools`, debug-подпись,
  `CARGO_TARGET_DIR=C:/mdlt-e2e`.
- Playwright `_android` (`device.webView`), а не `connectOverCDP` — тот с
  Android WebView не работает. Подключаться — только когда появился сокет
  `webview_devtools_remote_<pid>` нового процесса.
- Окружение процессу не передать, поэтому стенд пишет `<app_data>/e2e.env`
  через `adb shell run-as` (`MANGADL_E2E_MOCK`, `MANGADL_SERVER`,
  `MANGADL_UPDATE_ENDPOINT`, `MANGADL_HOME`…); читает его только
  devtools-сборка.
- **Засеянный дом:** `launchSignedIn` (`lib/flows.mjs`) создаёт сессию на
  локальном `mangadl-server` (dev-session, uuid устройства из `/v1/devices`) и
  кладёт файлы аккаунта в песочницу приложения (`seed` → `run-as`). На Android
  ник ставится на сервере до запуска, без `page.reload()` (грабли ниже).
- **Сеть:** mock-сайт и сервер стенда — `adb reverse tcp:PORT` на
  `127.0.0.1`. Не `10.0.2.2`: эмулятор, запущенный при `HTTP_PROXY` (VPN-прокси
  этого ПК), гонит TCP гостя через прокси, и `10.0.2.2` до ПК не доходит.
- Снимки — `adb exec-out screencap` (`page.screenshot()` на WebView
  размножает кадр); `app.reattach()` — подключиться к новому процессу после
  холодного старта; уведомления проверяются `dumpsys notification --noredact`,
  нажатие — uiautomator + `input tap`.

## ⚠️ Грабли сборки

1. **Фронт вшивается фичей `tauri/custom-protocol`, а не профилем.** В крейте
   `tauri` буквально `dev = !custom-protocol`. Без фичи WebView открывает
   `devUrl` (`localhost:5173`), а внутри эмулятора это сам эмулятор.
   `cargo tauri` подставляет фичу сам, прямой `cargo build` (и скрипт) — явно.
2. **TLS.** `rustls-platform-verifier` требует JNI и Java-классы в APK; без
   них каждый HTTPS-запрос падает паникой. На Android — вшитые корни Mozilla
   (`mangadl-core/src/http.rs::android_tls`); все клиенты строятся через
   `http::client_builder()`.
3. **Каталог конфига задаёт оболочка.** `directories` Android не знает, `HOME`
   у процесса не задан: `lib.rs` под `cfg(not(desktop))` передаёт
   `app_config_dir()` в `tokens::set_config_dir`.
4. **`beforeBuildCommand` считается от `ui/`**, а не от крейта.
5. **`UnsatisfiedLinkError: … Rust.create()` после обновления tauri/wry.**
   Kotlin-обвязку (`gen/android/…/generated/*.kt`) пишут build.rs wry/tauri,
   и только при `WRY_ANDROID_PACKAGE`, `WRY_ANDROID_LIBRARY`,
   `WRY_ANDROID_KOTLIN_FILES_OUT_DIR`, `TAURI_ANDROID_PROJECT_PATH`. Скрипт их
   задаёт. Разово, если `gen/android` скопирован из другого checkout или
   `CARGO_TARGET_DIR` собирался без них: `cargo clean [--release] -p tauri -p wry
   --target <цель>` в том же `CARGO_TARGET_DIR` (иначе Gradle: «No value
   passed for parameter 'activity'»).

### Две грабли Windows

1. **Пробел в пути ломает batch-обёртку NDK-линкера** (`…-clang.cmd`,
   `exit code 255`). Решение — `CARGO_TARGET_DIR` без пробелов (`C:/mdlt`).
2. **Симлинк в `jniLibs` требует Developer Mode.** `cargo tauri android build`
   кладёт `.so` симлинком; скрипт копирует сам и зовёт
   `gradlew assemble<Flavor><Variant> -x rustBuild…`.

## ⚠️ Грабли рантайма (проверено стендом)

- **Часы лимитера.** `governor` по умолчанию считает время по TSC (quanta), а
  в VM TSC скачет между vCPU: `until_ready()` засыпал навсегда, скачка вставала
  без ошибок (~9% прогонов). Лимитер — только на `MonotonicClock`
  (`http.rs`, тест `limiter_waits_about_one_period_after_burst`).
- **`emit` и вызовы плагина из потока скачки могут заблокироваться.** На
  Android они идут через канал wry к главному потоку (ограниченный), и скачка
  вставала. Поэтому прогресс и уведомления шлёт отдельный поток
  (`mobile_service.rs`), а скачка только кладёт сообщение и не ждёт; в
  очереди остаётся лишь свежий прогресс.
- **Старт foreground-service из фона запрещён** (Android 12+): обновления
  уведомления — прямым `notify`, остановка — через живой экземпляр сервиса
  (`pendingStop`, если STOP пришёл раньше старта).
- **`PendingIntent` уведомления — свой `requestCode`** (= id уведомления).
  С общим `0` Android склеивает интенты, и маршруты нажатий путаются.
- **Нажатие на уведомление:** живое приложение (`singleTask`) получает его в
  `onNewIntent`, холодный старт — в интенте запуска (`load()`). Rust забирает
  маршрут на возврате в окно (`Focused(true)`) и шлёт `notify://open`, как ПК;
  при холодном старте маршрут ждёт команды фронта `notify_take_route`.
- **От 4 уведомлений одного приложения Android сворачивает их в группу:**
  нажатие по свёрнутой группе просто открывает приложение, без маршрута.
- **`am force-stop` снимает и уведомления приложения;** убийство «как
  система» — `run-as dev.mangadl.app kill -9 <pid>`.
- **Отзыв доступа к хранилищу убивает процесс приложения:** в сценариях appop
  меняется только на `allow`, сброс — в конце.
- **`page.reload()` посреди IPC теряет ответы:** на Android ответы Tauri
  приходят через `eval("window.__TAURI_INTERNALS__.runCallback(…)")`, и в новом
  документе до init-скриптов это ошибка `reading 'runCallback'`.
- **Тач-события** (`ui/src/theme.css`): синтетический `mousemove` перед
  `click` после тапа (отсекается `sourceCapabilities.firesTouchEvents`),
  `env(safe-area-inset-*)` в WebView — нули (отступы даёт плагин `insets`),
  `:hover` после тапа залипает.

## Хранилище

- По умолчанию — внутри приложения (`app_data_dir/MangaDL`), без разрешений;
  Android стирает папку вместе с приложением.
- Общая папка `/storage/emulated/0/MangaDL` — с «Доступом ко всем файлам»
  (`MANAGE_EXTERNAL_STORAGE`; APK раздаём сами). `pick_output_dir`: доступ
  есть — общая папка, нет — системный экран разрешения и пока app-каталог.
- SAF не делаем, пока нет публикации в Google Play (Q-S5-2).

## Обновления APK

`mobile_updater.rs`: тот же `latest.json`, что у ПК, запись
`"platforms": { "android-aarch64": { "url": "https://…/MangaDL-X.apk", "version": "X" } }`
(`version` необязателен; на эмуляторе ключ `android-x86_64`). Проверка через
10 с после старта и раз в сутки; «Обновить до X» открывает ссылку в браузере.
Выкладку APK и запись в `latest.json` при релизе должен делать релизный скрипт
(передано S4).

## Тулчейн (один раз) — проверенный порядок

```powershell
# 1) JDK 17 (Temurin)
winget install --id EclipseAdoptium.Temurin.17.JDK -e --accept-package-agreements --accept-source-agreements
# 2) Android command-line tools → $env:LOCALAPPDATA\Android\Sdk\cmdline-tools\latest\
$sdk = "$env:LOCALAPPDATA\Android\Sdk"
Invoke-WebRequest "https://dl.google.com/android/repository/commandlinetools-win-11076708_latest.zip" -OutFile "$env:TEMP\clt.zip"
Expand-Archive "$env:TEMP\clt.zip" "$env:TEMP\clt" -Force
New-Item -ItemType Directory -Force "$sdk\cmdline-tools" | Out-Null
Move-Item "$env:TEMP\clt\cmdline-tools" "$sdk\cmdline-tools\latest"
```

```bash
# 3) лицензии + пакеты + NDK (в bash: PowerShell-пайп 'y' у sdkmanager не срабатывает)
SM="$ANDROID_HOME/cmdline-tools/latest/bin/sdkmanager.bat"
yes | "$SM" --licenses
yes | "$SM" "platform-tools" "platforms;android-34" "build-tools;34.0.0" "ndk;26.3.11579264"
# 4) rust-таргеты
rustup target add aarch64-linux-android x86_64-linux-android
```

Скрипт ждёт `JAVA_HOME` (JDK 17), `ANDROID_HOME` (по умолчанию
`%LOCALAPPDATA%\Android\Sdk`), NDK берёт свежий из `$ANDROID_HOME/ndk`. Уже
запущенные оболочки не подхватывают User-переменные — задавай их инлайн.

Android-проект: `cargo tauri android init` из `crates/mangadl-tauri` создаёт
`gen/android` (не коммитится); иконки — `cargo tauri icon icons/source.png`.
Манифест и `build.gradle.kts` скрипт патчит сам (`allowBackup="false"`,
подпись).

## AVIF

См. `AVIF-BUILD.md`: на Android по умолчанию оригинал без конвертации.

## Приёмка на телефоне

Спека S5: § 10.3 (сценарии приёмки) и § 14 (что нужно от пользователя). Вход
Google, скачка в фоне при выключенном экране, читалка тапами, синк с ПК,
уведомление и обновление APK.
