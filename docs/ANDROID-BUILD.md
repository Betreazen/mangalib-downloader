# Сборка Android APK (Фаза 7)

Дата: 2026-07-20. Статус: **APK собран и проверен на этой машине.** Тулчейн
поставлен с нуля, `cargo tauri android init` отработал, debug-APK
(`app-arm64-debug.apk`, arm64-v8a) собран. Ниже — воспроизводимый рецепт и
**две грабли Windows**, на которые ушло больше всего времени.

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
`aarch64-linux-android` (CI job `android-core`, Фаза 1). Всё платформенное —
только в оболочке `mangadl-tauri` за `#[cfg(target_os = "android")]`.

## Что уже сделано в коде

| Кусок | Файл | Состояние |
|-------|------|-----------|
| Абстракция хранилища | `mangadl-core/src/storage.rs` (`OutputStorage`) | готово с Фазы 1 — ядро пишет только через трейт |
| Android-корень вывода | `commands.rs::app_output_dir` (`#[cfg(not(desktop))]`) | **готово** — app-data-dir через `PathResolver`, скомпилировано под aarch64 |
| Выбор папки | `commands.rs::pick_output_dir` / `default_output_dir` | cfg-разделены: desktop — диалог; Android — возвращают app-dir |
| Раскладка на диск | `FsStorage` | переиспользуется как есть — app-dir на Android это обычный путь ФС |
| mobile entry / cdylib | `lib.rs` (`mobile_entry_point`), `Cargo.toml` (`crate-type`) | готово с Фазы 7 |
| SAF-папка (произвольная) | — | **follow-up** (см. §«Хранилище» ниже) |
| foreground-service | — | **follow-up** (см. §«Фоновая скачка») |

Решение по хранилищу (ponytail): на Android v1 пишем в **app external files
dir** — это реальный путь файловой системы, `FsStorage` работает без изменений
(ARCHITECTURE §11.1 прямо допускает «app-dir»). Произвольная SAF-папка через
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

NDK r26 собирает `aws-lc-sys`/`ring` под NDK без правок (проверено, Фаза 1).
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

## Хранилище на Android (§11.1)

- **v1 (задел, `android.rs`):** корень вывода = app external files dir через
  `app.path()` (Tauri `PathResolver`). `FsStorage` пишет туда напрямую — та же
  раскладка `<тайтл>/<источник>/<глава>/original|converted/` + CBZ, что desktop
  (DoD-3). Не требует SAF-разрешений, переживает переустановку скоупа.
- **follow-up (произвольная папка):** системный пикер SAF отдаёт `content://`
  URI, который `std::fs` не открывает. Тогда — вторая реализация
  `OutputStorage` (`SafStorage`) поверх `tauri-plugin-fs`/JNI DocumentFile.
  Ядро не меняется — оно знает только трейт.

## Фоновая скачка (§11.3)

Длинная скачка не должна убиваться ОС. Порядок (follow-up):

1. Android foreground-service с уведомлением на время джоба
   (`FOREGROUND_SERVICE` + `POST_NOTIFICATIONS`, Android 13+).
2. Прогресс — те же события `download://progress` в уведомление.
3. Устойчивость к обрывам уже есть: `skip-existing`/докачка в `service.rs`
   (перезапуск джоба продолжает с недокачанного).

Минимально для первого APK можно ограничиться keep-awake на время активного
экрана — foreground-service доложить, когда появится длинная фоновая скачка.

## AVIF на Android

См. `AVIF-BUILD.md`: по умолчанию **оригинал без конвертации** (фича `avif`
выключена). Собирать dav1d под NDK не требуется для v1.

## Паритет-чеклист Android (DoD-8)

Гейт — в `spec/migration-tauri-rust/MIGRATION-PLAN.md`. Для Android живьём:
APK ставится → поиск → тайтл → скачка → файлы в выбранной папке; мультисорс-поиск
и per-site панель работают; страницы читаемы (AVIF-оригинал или конвертация).
