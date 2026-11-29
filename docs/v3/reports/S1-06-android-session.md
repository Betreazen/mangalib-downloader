# S1-06 — сессия и вход на Android (поверх плагина S5)

Сессия S1, ветка `v3-s1`, 2026-11-30.

## Что сделано

- **`session_store`** (`mangadl-tauri/src/session_store.rs`) — Android-ветка
  на `tauri_plugin_mangadl_mobile::session_save/load/clear(app,
  "<server>/<user>", …)` (Keystore, плагин S5). Остальные ветки без
  изменений: Windows → Credential Manager, `MANGADL_HOME` → файл.
  `AppHandle` для плагина — static в `session_store` под
  `cfg(target_os = "android")`, задаётся в `setup_account`. Поле в
  `AccountHub` оказалось граблей из CLAUDE.md: drop-glue `AppHandle`
  затягивал оконный API в тестовый exe, и тесты `mangadl-tauri` не
  стартовали (`0xc0000139`).
- **Вход на Android** (`commands_s1::google_id_token`, cfg `not(desktop)`):
  `google_sign_in(app, WEB_CLIENT_ID, nonce)` в `spawn_blocking` → тот же
  `/v1/auth/google`, теперь с `nonce` (`client::login_google(…, nonce)`).
  `nonce` — 16 случайных байт, base64url. Сервер сверяет его с claim
  (S1-03).
- **Web client ID:** env процесса `MANGADL_GOOGLE_WEB_CLIENT_ID`, иначе
  вшитый при сборке (`option_env!`). Пусто → `auth://done` с ошибкой
  «вход на телефоне ещё не настроен (нет Web client ID)».
- ПК без изменений поведения: вход через браузер и loopback перенесён в
  `google_id_token` (cfg `desktop`); OAuth-клиент проверяется там же.

## Чтобы вход на телефоне заработал

1. В Google Cloud того же проекта создать OAuth client **Web application**,
   его Client ID — это `WEB_CLIENT_ID` (Android-клиент с SHA-1 подписи APK
   тоже нужен по правилам Credential Manager, его настраивает S5).
2. Сборка APK с `MANGADL_GOOGLE_WEB_CLIENT_ID=<Web client ID>` в окружении.
3. На сервере дописать этот Web client ID в `MANGADL_GOOGLE_CLIENT_IDS`
   через запятую (`aud` у Android-токена — Web client).

## Проверки

- `cargo clippy -p mangadl-account -p mangadl-tauri --all-targets -- -D warnings` и `cargo clippy -p mangadl-tauri --no-default-features -- -D warnings` — exit 0.
- `cargo test -p mangadl-account -p mangadl-tauri` — 0 упавших (tauri lib 15, ipc_contract 24).
- Android: `CARGO_TARGET_DIR=C:/mdlt-s1 node tools/e2e/build-android.mjs` — APK x86_64 собран (Android-ветки `session_store` и входа компилируются вместе с плагином). `gen/android` скопирован у S5 (он не в git), путь к плагину переписан на `.worktrees/s1`.
- На эмуляторе не запускал: он общий с S5. Без Web client ID вход дальше «вход на телефоне ещё не настроен» не идёт по построению.
