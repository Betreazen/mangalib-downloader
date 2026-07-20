# Сборка Android APK (задел Фазы 7)

Дата: 2026-07-20. Статус: **код-задел готов; APK не собран здесь** — на машине
разработки нет Android SDK/NDK/Java и rust-таргетов. Инструкция ниже —
воспроизводимый рецепт для машины с настроенным тулчейном.

Ядро (`mangadl-core`) платформонезависимо и уже проверено под
`aarch64-linux-android` (CI job `android-core`, Фаза 1). Всё платформенное —
только в оболочке `mangadl-tauri` за `#[cfg(target_os = "android")]`.

## Что уже сделано в коде (задел)

| Кусок | Файл | Состояние |
|-------|------|-----------|
| Абстракция хранилища | `mangadl-core/src/storage.rs` (`OutputStorage`) | готово с Фазы 1 — ядро пишет только через трейт |
| Android-корень вывода | `mangadl-tauri/src/android.rs` | **задел** (app-dir через `PathResolver`, не скомпилирован) |
| Раскладка на диск | `FsStorage` | переиспользуется как есть — app-dir на Android это обычный путь ФС |
| SAF-папка (произвольная) | — | **follow-up** (см. §«Хранилище» ниже) |
| foreground-service | — | **follow-up** (см. §«Фоновая скачка») |

Решение по хранилищу (ponytail): на Android v1 пишем в **app external files
dir** — это реальный путь файловой системы, `FsStorage` работает без изменений
(ARCHITECTURE §11.1 прямо допускает «app-dir»). Произвольная SAF-папка через
системный пикер — отдельный шаг, не блокер для первого APK.

## 0. Тулчейн (один раз)

```powershell
# JDK 17 (Temurin) и переменные
winget install EclipseAdoptium.Temurin.17.JDK
$env:JAVA_HOME = "C:\Program Files\Eclipse Adoptium\jdk-17..."

# Android SDK command-line tools + NDK (через Android Studio или sdkmanager)
#   ANDROID_HOME = C:\Users\<you>\AppData\Local\Android\Sdk
#   NDK_HOME     = $ANDROID_HOME\ndk\<version>   (r26+; собирает aws-lc-sys, см. Фазу 1)
sdkmanager "platform-tools" "platforms;android-34" "build-tools;34.0.0" "ndk;26.3.11579264"

# rust-таргеты Android (4 ABI; минимум arm64 для устройства)
rustup target add aarch64-linux-android armv7-linux-androideabi i686-linux-android x86_64-linux-android

# tauri-cli v2 (если ещё нет)
cargo install tauri-cli --version "^2" --locked
```

Проверка: `cargo tauri --version`, `echo $env:ANDROID_HOME`, `echo $env:NDK_HOME`.

## 1. Инициализация Android-проекта Tauri

Из `mangadl/crates/mangadl-tauri`:

```powershell
npm --prefix ../../ui run build          # фронт → ui/dist (как для desktop)
cargo tauri android init                 # создаёт gen/android (Gradle-обёртка)
```

`init` генерит `gen/android/` — его коммитим (как `gen/schemas`). При первом
запуске проверить `gen/android/app/src/main/AndroidManifest.xml`:

- `<uses-permission android:name="android.permission.INTERNET"/>` — обязателен
  (скачка); Tauri обычно добавляет сам.
- Для foreground-service (см. ниже) — `FOREGROUND_SERVICE` + `POST_NOTIFICATIONS`.

## 2. Dev-прогон на устройстве/эмуляторе

```powershell
$env:MANGADL_MODE = ""                    # обычный режим (site-test — для QA)
cargo tauri android dev                   # ставит debug-APK, живой reload фронта
```

Прогнать паритет-мини (DoD-8): поиск → тайтл → выбор глав → скачка → проверить
файлы в app-dir (`/sdcard/Android/data/dev.mangadl.app/files/...` через
`adb shell` или файловый менеджер). Мультисорс-поиск и per-site панель
(`MANGADL_MODE=site-test`) — те же Svelte-роуты.

## 3. Релизный APK + подпись

```powershell
# ключ (один раз)
keytool -genkey -v -keystore mangadl.jks -keyalg RSA -keysize 2048 -validity 10000 -alias mangadl

# gen/android/keystore.properties (НЕ коммитить — в .gitignore):
#   storeFile=...\mangadl.jks
#   keyAlias=mangadl
#   storePassword=...
#   keyPassword=...

cargo tauri android build                 # release AAB + APK в gen/android/app/build/outputs/
cargo tauri android build --apk           # только APK, если не нужен AAB для Play
```

APK ставится `adb install <path>.apk`. Секреты (keystore, пароли) — вне репо
(правило security), как и `tokens.json`.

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
