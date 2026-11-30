# S5-10 — релизная подпись APK (D62) и чек-лист живого Android

Сессия S5, 2026-11-30. Ветка `v3-s5`.

## Итог

- Release-сборка aarch64 подписана ключом D62. `apksigner verify
  --print-certs` проходит (схема v2), сертификат `CN=MangaDL, O=MangaDL`,
  **SHA-1 `cdf814537724b274c8a6f39156e4378b3dd67b16`** — совпадает с
  `CD:F8:14:53:77:24:B2:74:C8:A6:F3:91:56:E4:37:8B:3D:D6:7B:16`.
  APK 29.9 МБ (`classes.dex` 2.4 МБ после R8, `.so` 26.9 МБ).
- Release-вариант с R8 проверен на эмуляторе (x86_64, та же подпись,
  `debuggable=false`): из Kotlin отвечают `insets`, Keystore
  (`session_selftest` = true), `storage_status`, Credential Manager
  (`[no_credential]` — на эмуляторе нет аккаунта, ожидаемо) и
  `app_bootstrap`. Буфер падений logcat пуст: R8 классы плагина не вырезал.
- Debug-сборка стенда не изменилась: `smoke` и `plugin` на Android 2/2 после
  правок; ранее в этой порции `regress --android` 5/5.
- Пароль не попадает ни в репозиторий, ни в лог сборки (лог проверен:
  нет ни пароля, ни слова «password»).

## Как устроено

- `gen/android` в `.gitignore` (его создаёт `cargo tauri android init`),
  поэтому подпись лежит в отслеживаемом `scripts/android-signing.gradle`
  (Groovy: `android {}` доступен без классов AGP на classpath скрипта).
  `scripts/android-apk.sh` дописывает в `gen/android/app/build.gradle.kts`
  строку `apply(from = …)` идемпотентно, как уже делает с `allowBackup` в
  манифесте. Без ключа в env файл ничего не меняет.
- `SIGN=release ./scripts/android-apk.sh aarch64 [build]` — gradle-вариант
  Release. Ключ берётся из env `MANGADL_ANDROID_KEYSTORE`,
  `MANGADL_ANDROID_KEY_ALIAS`, `MANGADL_ANDROID_KEY_PASSWORD`; по умолчанию из
  `~/.mangadl-secrets/android-release.jks`, alias `mangadl` и
  `android-release.password` (как `release.ps1`). Путь для gradle
  переводится через `cygpath -w`.
- Нет ключа или пароля — скрипт сразу (до сборки фронта и `.so`) выходит с
  кодом 2: «нет релизного ключа: нужен … и пароль».

### Отступление от формулировки D62

Подпись включается флагом `SIGN=release`, а не `PROFILE=release`.
`PROFILE` — профиль Rust (`.so`), и стенд собирает с `PROFILE=release`
(`build-android.mjs`). Ему нужен отлаживаемый debug-вариант gradle с
debug-подписью: на нём держатся `run-as` (засев `e2e.env`, дома) и CDP.
Если привязать ключ к `PROFILE=release`, стенд сломается. Рабочая сборка
на телефон:
`MANGADL_GOOGLE_WEB_CLIENT_ID=<Web id> SIGN=release PROFILE=release ./scripts/android-apk.sh aarch64`.

## Чек-лист пользователя

Спека S5 § 14: Web client, Android client debug (SHA-1
`95:BC:C3:A7:EE:6D:AB:EA:F6:A7:46:A8:3C:AF:82:AD:3E:AA:A2:A9`) и release
(SHA-1 выше), test users и allowlist, резервная копия ключа вне ПК,
телефон (arm64, Android 7+, Play services, USB-отладка), первая установка
и ручная приёмка § 10.3. Отдельный client `dev.mangadl.app.e2e` не нужен:
стенд ставит `dev.mangadl.app` с debug-подписью.

## Замечание

Релизный APK нельзя поставить поверх debug-APK (другая подпись): сначала
`adb uninstall dev.mangadl.app`. Пробная проверка так и сделала и в конце
удалила релизную сборку, чтобы стенд ставил свою.
