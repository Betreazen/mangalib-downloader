# S5-04 — мобильный плагин, сессия в Keystore, вход Google, rusqlite под Android

Сессия S5, ветка `v3-s5`, 2026-11-29. Спека S5 §§ 3, 4.1, 4.2, этап A.

## Итог

Плагин `tauri-plugin-mangadl-mobile` собран и проверен на эмуляторе
сценарием `plugin` — **6/6 ✔**:

| Что | Результат на AVD `mangadl` |
| --- | --- |
| `insets` | `{top: 48.8, bottom: 24, left: 0, right: 0}` dp — настоящие отступы статус-бара и жестовой панели (в WebView `env(safe-area-inset-*)` даёт нули) |
| `open_url` | `https://example.com` открывает Chrome, приложение живо; `file://` отклоняется |
| Сессия в Keystore | записать → прочитать → удалить сошлось (`session_selftest`) |
| Вход Google | вызов доходит до Credential Manager: с фиктивным client ID ответ `[no_credential] нет аккаунта Google на устройстве`, приложение не падает |

rusqlite `bundled` собирается под `x86_64-` и `aarch64-linux-android`
(C-SQLite NDK-клэнгом, ELF правильной архитектуры). В CI `android-core`
добавлены шаги: плагин под Android и `mangadl-account` — сам включится,
когда S1 добавит крейт.

## Что сделано

**Плагин** (`mangadl/crates/tauri-plugin-mangadl-mobile`, Kotlin в
`android/` крейта — не в `gen/android`, который пересоздаётся):

- IPC-команды фронта: `insets`, `open_url` (только http/https). На ПК —
  заглушки: нули и отказ (на ПК ссылки открывает `tauri-plugin-opener` S1).
- **Rust-API для S1, не IPC** — токены не должны быть доступны JS:
  - `session_save / session_load / session_clear(app, key, …)` — AES-GCM
    ключом Android Keystore (неэкспортируемый, alias `mangadl-session`),
    шифртекст `iv ‖ ct` в приватных `SharedPreferences` (`commit`, не
    `apply`). Если ключ пересоздан (сброс блокировки экрана), `load` отдаёт
    `None` — нужен вход, а не падение.
  - `google_sign_in(app, web_client_id, nonce)` — Credential Manager,
    `GetSignInWithGoogleOption` (кнопка «Sign in with Google», как в
    спеке), `nonce` передаётся в токен. Блокирует поток до выбора аккаунта,
    звать из `spawn_blocking`. Ошибки по-русски: «вход отменён», «нет
    аккаунта Google на устройстве», `<тип>: <текст>`.
- Пробы для стенда (`session_selftest`, `google_sign_in_probe`) проверяют
  путь до Kotlin и обратно, секретов не возвращают.
- Зарегистрирован в `mangadl-tauri` на всех платформах (`lib.rs`, одна
  строка), capability `capabilities/mobile.json` — точки встраивания в зону
  S1, отмечаю.

**Решение по `tauri-plugin-google-auth`** (спека § 4.1 «сначала спайк
готового»): **не берём.** v0.5.1 не поддерживает `nonce` (спека и сервер
S1 его требуют), использует One Tap `GetGoogleIdOption` вместо кнопки, тянет
okhttp, gson, coroutines, material, устаревший `security-crypto` и обмен
access-токенов, который нам не нужен. Своя команда — ~50 строк Kotlin и три
зависимости (`credentials`, `credentials-play-services-auth`, `googleid`).

**Для S1** — как подключить Android-ветку `session_store`:

```rust
#[cfg(target_os = "android")]
return tauri_plugin_mangadl_mobile::session_save(app, &format!("{server}/{user}"), session);
// load → session_load(...)?, clear → session_clear(...)
```

Вход на Android: `tauri_plugin_mangadl_mobile::google_sign_in(&app,
WEB_CLIENT_ID, Some(&nonce))` → `id_token` → `/v1/auth/google {id_token,
nonce, device:{platform:"android"}}` (сервер уже принимает `aud` списком).

## Стенд на эмуляторе — довёл до стабильности

Первые прогоны `--android` плавали. Причины и что сделано:

1. **`page()` WebView зависал на раннем старте.** Подключаемся только после
   появления сокета `webview_devtools_remote_<pid>` нового процесса (замер:
   ~2 с от старта). Повтор — с **новым** подключением к устройству:
   `AndroidWebView.page()` кэширует зависший промис, повтор на том же
   объекте бесполезен.
2. **Скачка вставала:** туннель `adb reverse` изредка «глотает» запрос
   (по журналу mock — запрос страницы не дошёл). Ядро рвёт его по
   connect/read-таймауту 30 с и повторяет, так что ожидание скачки на
   эмуляторе — 180 с. Mock отвечает `Connection: close`. В журнал прогона
   пишется хвост запросов mock (`mockHits`), чтобы такое было видно сразу.
   Пробовал `10.0.2.2` (NAT эмулятора) — на этом ПК до хоста не доходит
   (поиск висел 3 из 3), остался `adb reverse`.
3. Шторку Google закрываем «Назад», только если сверху чужое окно —
   иначе «Назад» закрывал само приложение.
4. **Сборка APK:** после первого включения `WRY_ANDROID_*` нужен разовый
   `cargo clean -p tauri -p wry` для Android-цели, иначе старый
   `TauriActivity.kt` и новая Android-библиотека tauri не сходятся (Gradle:
   «No value passed for parameter 'activity'»). Записано в ANDROID-BUILD.md.

После правок подряд: `smoke --android` 5/5, `plugin --android` 6/6.

## Гейты

```text
cargo fmt --all --check                                   — ok (после cargo fmt плагина)
cargo clippy --workspace --all-targets -- -D warnings     — exit 0
cargo clippy -p tauri-plugin-mangadl-mobile --target x86_64-linux-android -- -D warnings — exit 0
cargo test --workspace                                    — exit 0, 31 × test result: ok, 0 FAILED
cargo check -p mangadl-tauri --no-default-features        — exit 0
npm --prefix tools/e2e test                               — 2/2
node tools/e2e/run.mjs plugin --android                   — 6/6 ✔
node tools/e2e/run.mjs smoke --android (5 раз подряд)     — 5/5 ✔
```

После `git merge v3` (до S4-02), `CARGO_BUILD_JOBS=4`.

## Дальше

- **S5-05:** перенос сценариев S4 (`tools/s4` → `tools/e2e`), одна проверка
  тостов, закрытие exe при трее (просьба оркестратора).

Этап A спеки (не ждёт ПК-фазу):

- Плагин: foreground-service скачки с прогрессом в уведомлении (§ 7) и
  «Доступ ко всем файлам» для общей папки (§ 8).
- Стенд: сценарии для S1 «два устройства через локальный сервер», как
  только в клиенте появятся вход и синк; React-экраны S2 — когда фронт
  будет в v3.
