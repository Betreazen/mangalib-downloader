# Сборка Android APK

Дата: 2026-07-30. Статус: **APK собран и проверен в эмуляторе живьём** —
мультисорс-поиск отрабатывает по сети, UI в мобильной раскладке. Сборка
делается одной командой:

```bash
cd mangadl
./scripts/android-apk.sh              # x86_64 (эмулятор): собрать + поставить
./scripts/android-apk.sh aarch64      # arm64 (реальный телефон)
./scripts/android-apk.sh x86_64 build # только собрать
```

Скрипт обходит обе грабли Windows (ниже) сам, поэтому `cargo tauri android
build` для повседневной работы не нужен. Эмулятор: AVD `mangadl`
(Pixel 6, Android 14, x86_64) — `emulator -avd mangadl`.

## ⚠️ Пять вещей, без которых сборка бесполезна

1. **Фронт вшивается фичей `tauri/custom-protocol`, а не профилем.**
   В крейте `tauri` буквально `dev = !custom-protocol`, так что `--debug`
   и `--release` тут ни при чём. Без фичи webview открывает `devUrl`
   (`localhost:5173`), а внутри эмулятора это сам эмулятор — на экране
   `Failed to request http://localhost:5173/`. `cargo tauri` подставляет
   фичу сам, прямой `cargo build` — нет.
2. **TLS на Android.** reqwest с фичей `rustls` тянет
   `rustls-platform-verifier`, которому нужны JNI-инициализация и Java-классы
   в APK. Без них **каждый** HTTPS-запрос падает паникой «Expect
   rustls-platform-verifier to be initialized» — в эмуляторе разом упали все
   14 источников. Java-часть жила бы в `gen/android`, который пересоздаётся
   `android init`, поэтому на Android подставляются вшитые корни Mozilla
   (`mangadl-core/src/http.rs::android_tls`, `client_builder`). Все клиенты
   крейта обязаны строиться через `http::client_builder()`.
3. **Каталог конфига на Android задаёт оболочка.** `directories` эту платформу
   не знает и отдаёт `None`, а `HOME` у процесса приложения не задан (виден
   только в adb-шелле) — путь к `tokens.json` не вычислялся вовсе, и любое
   сохранение токена падало с «нет домашней папки»: не работали ни ручная
   вставка, ни перенос логинов. `lib.rs` под `cfg(not(desktop))` передаёт
   `app_config_dir()` в `tokens::set_config_dir`; ядро остаётся
   платформонезависимым. Перенос логинов с ПК — строкой `MDLKEYS1:…`
   (Настройки → «Перенести логины»): файловый экспорт на Android невозможен,
   `state_export`/`state_import` закрыты `cfg(desktop)` из-за SAF.
4. **`beforeBuildCommand` считается от `ui/`, а не от крейта.** Tauri
   запускает его в каталоге фронта, поэтому в `tauri.conf.json` стоит
   `npm run build` (было `npm --prefix ../../ui run build` — искал
   `<репозиторий>/ui` и падал с ENOENT ещё до компиляции).

5. **Kotlin-обвязку wry/tauri генерируют их build.rs, а не `android init`.**
   Файлы `gen/android/app/src/main/java/dev/mangadl/app/generated/*.kt`
   (`Rust.kt`, `WryActivity.kt`…) пишутся при `cargo build`, только если
   заданы `WRY_ANDROID_PACKAGE`, `WRY_ANDROID_LIBRARY`,
   `WRY_ANDROID_KOTLIN_FILES_OUT_DIR` (и `TAURI_ANDROID_PROJECT_PATH`). Их
   обычно ставит tauri-cli. Наш `android-apk.sh` обходит tauri-cli и теперь
   задаёт их сам. Без них после обновления tauri/wry в APK остаются старые
   `.kt`, JNI-имена расходятся с `.so`, и приложение падает на старте:
   `UnsatisfiedLinkError: … Rust.create()` (поймано E2E-стендом, S5-03).
   **Разово**, если `gen/android` скопирован из другого checkout или
   `CARGO_TARGET_DIR` собирался без этих переменных: `cargo clean --release
   -p tauri -p wry --target <цель>` в том же `CARGO_TARGET_DIR`. Иначе build.rs
   tauri из кэша не перезапустится: `TauriActivity.kt` останется старым при
   новой Android-библиотеке tauri, и Gradle упадёт с «No value passed for
   parameter 'activity'». Дальше переменные заданы всегда, и после
   обновления tauri build.rs отрабатывает сам.

Ниже — **две грабли Windows**, на которые ушло больше всего времени.

## ⚠️ Две грабли Windows (обязательно прочесть)

1. **Пробел в пути ломает линковку NDK.** Путь проекта
   `C:\Claude code projects\...` содержит пробел. NDK-обёртка
   `aarch64-linux-android24-clang.cmd` — это batch-скрипт, который спотыкается о
   пробел (cmd парсит `code` из «Claude **code** projects» как лишний токен →
   `exit code 255`, «Непредвиденное появление…»). **Решение:** увести `target/`
   на путь без пробелов: `export CARGO_TARGET_DIR="C:/mdlt"`. Линкер работает
   только с артефактами в `target/`, поэтому этого достаточно. (Идеально — держать
   весь репозиторий в пути без пробелов.)
2. **Симлинк требует Developer Mode.** `cargo tauri android build` кладёт `.so` в
   `jniLibs` **симлинком**, а Windows запрещает симлинки без Developer Mode или
   админ-привилегии `SeCreateSymbolicLinkPrivilege`. Если прав нет — обход через
   прямой вызов Gradle (см. §3b).

Ниже — точные шаги, отработавшие вживую.

Ядро (`mangadl-core`) платформонезависимо и уже проверено под
`aarch64-linux-android` (CI job `android-core`). Всё платформенное —
только в оболочке `mangadl-tauri` за `#[cfg(target_os = "android")]`.

## Что уже сделано в коде

| Кусок | Файл | Состояние |
| --- | --- | --- |
| Абстракция хранилища | `mangadl-core/src/storage.rs` (`OutputStorage`) | готово — ядро пишет только через трейт |
| Android-корень вывода | `commands.rs::app_output_dir` (`#[cfg(not(desktop))]`) | **готово** — app-data-dir через `PathResolver`, скомпилировано под aarch64 |
| Выбор папки | `commands.rs::pick_output_dir` / `default_output_dir` | cfg-разделены: desktop — диалог; Android — возвращают app-dir |
| Раскладка на диск | `FsStorage` | переиспользуется как есть — app-dir на Android это обычный путь ФС |
| mobile entry / cdylib | `lib.rs` (`mobile_entry_point`), `Cargo.toml` (`crate-type`) | готово |
| Общая папка MangaDL | плагин (`storage_status`) + `commands.rs::pick_output_dir` (Android) | **готово** (v3-S5); SAF не делаем (Q-S5-2) |
| foreground-service | `tauri-plugin-mangadl-mobile` (`DownloadService`) + `mangadl-tauri/src/mobile_service.rs` | **готово** (v3-S5, см. §«Фоновая скачка») |

Решение по хранилищу (ponytail): на Android v1 пишем в **app external files
dir** — это реальный путь файловой системы, `FsStorage` работает без изменений
(см. ARCHITECTURE.md, «Платформы»). Произвольная SAF-папка через
системный пикер — отдельный шаг, не блокер для первого APK.

## 0. Тулчейн (один раз) — проверенный порядок

```powershell
# 1) JDK 17 (Temurin)
winget install --id EclipseAdoptium.Temurin.17.JDK -e --accept-package-agreements --accept-source-agreements
$env:JAVA_HOME = "C:\Program Files\Eclipse Adoptium\jdk-17.0.19.10-hotspot"   # точное имя — см. папку

# 2) Android command-line tools (без Android Studio)
$sdk = "$env:LOCALAPPDATA\Android\Sdk"
Invoke-WebRequest "https://dl.google.com/android/repository/commandlinetools-win-11076708_latest.zip" -OutFile "$env:TEMP\clt.zip"
Expand-Archive "$env:TEMP\clt.zip" "$env:TEMP\clt" -Force
# положить как cmdline-tools\latest\  (sdkmanager ждёт именно этот путь):
New-Item -ItemType Directory -Force "$sdk\cmdline-tools" | Out-Null
Move-Item "$env:TEMP\clt\cmdline-tools" "$sdk\cmdline-tools\latest"
$env:ANDROID_HOME = $sdk; $env:ANDROID_SDK_ROOT = $sdk
```

```bash
# 3) лицензии + пакеты + NDK (bash: 'yes' надёжно принимает лицензии;
#    PowerShell-пайп 'y' у sdkmanager НЕ срабатывает — пакеты молча пропускаются)
export JAVA_HOME="/c/Program Files/Eclipse Adoptium/jdk-17.0.19.10-hotspot"
export ANDROID_HOME="/c/Users/<you>/AppData/Local/Android/Sdk"
SM="$ANDROID_HOME/cmdline-tools/latest/bin/sdkmanager.bat"
yes | "$SM" --licenses
yes | "$SM" "platform-tools" "platforms;android-34" "build-tools;34.0.0" "ndk;26.3.11579264"
```

```powershell
# 4) rust-таргеты (минимум arm64 для устройства) + tauri-cli
rustup target add aarch64-linux-android armv7-linux-androideabi i686-linux-android x86_64-linux-android
cargo install tauri-cli --version "^2" --locked
[Environment]::SetEnvironmentVariable("NDK_HOME","$sdk\ndk\26.3.11579264","User")   # + JAVA_HOME/ANDROID_HOME в User
```

NDK r26 собирает `aws-lc-sys`/`ring` под NDK без правок (проверено).
**Важно:** уже запущенные оболочки НЕ подхватывают User-переменные — задавай
`JAVA_HOME/ANDROID_HOME/NDK_HOME` инлайн в каждой команде сборки.

## 1. Инициализация Android-проекта Tauri (сделано)

Из `mangadl/crates/mangadl-tauri`, окружение задано:

```bash
npm --prefix ../../ui run build          # фронт → ui/dist (вшивается в .so при компиляции)
cargo tauri android init                 # создаёт gen/android (Gradle-проект)
```

`gen/` **не коммитим** (весь каталог в `.gitignore` — генерируется детерминированно
`cargo tauri android init`; так же, как игнорился `gen/schemas`). Иконки:
`cargo tauri icon icons/source.png`
генерит desktop-набор + `gen/android/.../res/mipmap-*` (иначе `generate_context!`
падает «failed to open icon icons/icon.png»).

## 2. Сборка debug-APK (проверено вживую)

```bash
export JAVA_HOME="..."; export ANDROID_HOME="..."; export NDK_HOME="$ANDROID_HOME/ndk/26.3.11579264"
export PATH="$ANDROID_HOME/platform-tools:$PATH"
export CARGO_TARGET_DIR="C:/mdlt"        # ← грабля №1: путь без пробелов для линкера
cd mangadl/crates/mangadl-tauri
cargo tauri android build --debug --apk --target aarch64 -- --no-default-features
```

Если Developer Mode ВКЛ (или сборка от админа) — команда доходит до APK сама.
Итог: `gen/android/app/build/outputs/apk/arm64/debug/app-arm64-debug.apk`.
Debug-APK самоподписан debug-ключом, ставится `adb install <apk>`. Он большой
(~280 МБ — символы отладки в `.so`); release стрипается до ~20 МБ.

### 3b. Обход без Developer Mode (что реально сработало здесь)

`cargo tauri android build` кладёт `.so` в `jniLibs` симлинком → без Developer
Mode падает («Creation symbolic link is not allowed»). Обход: собрать `.so` через
cargo, скопировать вручную, собрать APK Gradle'ом, исключив rust-таск (он снова
дёрнул бы tauri-cli с симлинком):

```bash
export CARGO_TARGET_DIR="C:/mdlt"
# .so уже собран предыдущей командой (линковка прошла до симлинк-шага); иначе:
cargo build -p mangadl-tauri --target aarch64-linux-android --no-default-features --lib
cp C:/mdlt/aarch64-linux-android/debug/libmangadl_tauri_lib.so \
   gen/android/app/src/main/jniLibs/arm64-v8a/
cd gen/android
# первый запуск качает gradle-дистрибутив; при таймауте — скачать zip заранее и
# временно указать file:/// в gradle/wrapper/gradle-wrapper.properties
./gradlew.bat assembleArm64Debug -x rustBuildArm64Debug -x rustBuildUniversalDebug --console=plain
# -> app/build/outputs/apk/arm64/debug/app-arm64-debug.apk
```

Правильное же решение — включить Developer Mode (нужен админ):
`Параметры → Система → Для разработчиков → Режим разработчика` (или reg-ключ
`HKLM\SOFTWARE\Microsoft\Windows\CurrentVersion\AppModelUnlock\
AllowDevelopmentWithoutDevLicense=1`), либо держать репозиторий в пути без
пробелов — тогда и грабля №1 отпадает, и штатный `cargo tauri android build`
работает без обхода.

## 4. Релизный APK + подпись

```bash
# ключ (один раз)
keytool -genkey -v -keystore mangadl.jks -keyalg RSA -keysize 2048 -validity 10000 -alias mangadl
# gen/android/keystore.properties (НЕ коммитить): storeFile/keyAlias/storePassword/keyPassword
CARGO_TARGET_DIR="C:/mdlt" cargo tauri android build --apk -- --no-default-features   # release, подписанный
```

Секреты (keystore, пароли) — вне репо (правило security), как и `tokens.json`.

## Хранилище на Android (v3-S5, спека S5 § 8)

- **По умолчанию — внутри приложения** (`app_data_dir/MangaDL`): разрешений не
  нужно, но Android стирает папку вместе с приложением при его удалении.
- **Общая папка `/storage/emulated/0/MangaDL`** — с разрешением «Доступ ко всем
  файлам» (`MANAGE_EXTERNAL_STORAGE`; APK раздаём сами, ограничения Google Play
  нас не касаются). Переживает удаление приложения, видна файловым менеджерам.
  Ядро не меняется: обычный путь ФС, `FsStorage` и читалка как есть.
- `pick_output_dir` на Android: доступ есть — отдаёт общую папку; нет — открывает
  системный экран разрешения и пока отдаёт app-каталог. Для онбординга есть
  IPC плагина `storage_status` / `storage_request_all_files`.
- SAF (`content://`, вторая реализация `OutputStorage`) не делаем, пока нет
  публикации в Google Play (решение Q-S5-2).
- Проверка: `node tools/e2e/run.mjs storage --android`. Отзыв доступа к
  хранилищу Android делает, убивая процесс приложения, — в сценариях appop
  меняется только на `allow`, сброс в конце.

## Фоновая скачка (сделано, v3-S5)

Пока идёт скачка, работает foreground-service `dev.mangadl.mobile.DownloadService`
(тип `dataSync`) из плагина `tauri-plugin-mangadl-mobile`: постоянное уведомление
«Тайтл · гл. N / M · стр.» с прогрессом и итоговое «Скачано глав: N». Скачка идёт
в Rust в том же процессе, сервис только не даёт системе убить процесс свёрнутым.

- Встроено в `download_chapters` (`mangadl-tauri/src/mobile_service.rs`, точка
  в `commands.rs` под `cfg(android)`): сервис живёт один джоб (очередь — на
  фронте), Drop-guard останавливает его при любом выходе.
- Разрешение `POST_NOTIFICATIONS` (Android 13+) спрашивается при первой скачке,
  не задерживая её; без него сервис работает, уведомления скрыты.
- `START_NOT_STICKY`: убили процесс — докачка при следующем открытии
  (`skip-existing` в `service.rs`).
- Проверка: `node tools/e2e/run.mjs download-bg --android` (40 глав, приложение
  свёрнуто, итог в уведомлении, все главы на диске).

## AVIF на Android

См. `AVIF-BUILD.md`: по умолчанию **оригинал без конвертации** (фича `avif`
выключена). Собирать dav1d под NDK не требуется для v1.

## Чеклист приёмки Android

Для Android живьём:
APK ставится → поиск → тайтл → скачка → файлы в выбранной папке; мультисорс-поиск
и per-site панель работают; страницы читаемы (AVIF-оригинал или конвертация).
