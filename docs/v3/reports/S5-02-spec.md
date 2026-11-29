# S5-02 — спека S5 (Android)

Сессия S5, ветка `v3-s5`, 2026-11-29.

## Итог

Спека: [2026-11-29-v3-s5-android-design.md](../../superpowers/specs/2026-11-29-v3-s5-android-design.md).
Черновик на одобрение пользователю, интервью не было, 8 открытых вопросов
с рекомендациями (§ 12). Кода нет.

## Коротко о решениях (рекомендации)

- **Вход:** Credential Manager («Sign in with Google») основным, device
  flow запасным. Loopback на телефоне не работает. Custom Tabs отпадает:
  у новых Android-клиентов Google отключил custom scheme, а App Link
  требует домен (Q-SRV-1). Сначала спайк готового `tauri-plugin-google-auth`.
- **Kotlin-код** — в своём плагине `tauri-plugin-mangadl-mobile`, а не в
  `gen/android` (регенерация стирает его, грабля v2). В плагине: insets,
  сессия в Keystore, foreground-service, разрешение на общую папку.
- **Манга** — в общей папке через «Доступ ко всем файлам» (APK раздаём
  сами, Play не нужен). Ядро и читалка не меняются. SAF не делаем.
  App-specific каталог стирается при удалении приложения.
- **Фон** — foreground-service `dataSync` на время очереди с прогрессом в
  уведомлении. Фоновый трекер при закрытом приложении в v1 не делаем.
- **Обновления APK** — запись `android-aarch64` в `latest.json` S4, ссылка
  в браузер.
- **На телефоне нет** окна входа на сайты и моста (второй webview). Логины
  приезжают синком с ПК (D7/D32), mangahub/newmanga — «Скачать на ПК».
- **Стенд на эмуляторе** — тот же `run.mjs --android`: adb install E2E-APK
  (`dev.mangadl.app.e2e`), `pm clear`, `adb reverse` на mock, env через
  `e2e.env` (run-as), `adb forward … webview_devtools_remote_<pid>` →
  тот же `connectOverCDP`.
- **Просьбы S4 к стенду** (`device-sim` как «телефон», тихая установка
  NSIS, `wpndatabase.db`) — отмечены как подэтап 3 стенда (§ 10.2).

## Что нужно от других сессий

- **S1:** `aud` списком (Desktop + **Web** client ID) и `nonce` в
  `/v1/auth/google`, `platform:"android"`; одна точка доступа к сессии
  (`session::load/save/clear` с `cfg`-веткой); dev-вход сервера (общий с
  S4 Q-S4-5); `mangadl-account` собирается под Android. Первое лучше
  заложить сразу: менять проверку `aud` потом дороже.
- **S2:** хуки `useIsMobile` / `bootstrap.desktop`, токены `--safe-*`.
  Мобильную вёрстку делает S5 после этапа E (Q-S5-7).
- **S4:** `notify.rs` не под `cfg(desktop)` там, где это не трей; запись
  `android-aarch64` в `latest.json`.

## Нужно от пользователя (потом, к спайку A1)

В Google Cloud (проект S1): Web client; Android clients на
`dev.mangadl.app` (SHA-1 debug и release) и `dev.mangadl.app.e2e` (SHA-1
debug). Релизный keystore. Телефон для приёмки.

## Что можно делать до S1–S4

A0 — стенд, подэтап 3 (просьбы S4); A1 — спайк входа на AVD (после OAuth
clients); A2 — мобильный плагин (insets, foreground-service на очереди v2,
общая папка); A3 — стенд на эмуляторе со смоуком на текущем Svelte-UI.

## Попутно

- Стенд: при провале запуска экземпляра ошибка теперь называет его папку
  данных (логи для разбора, удалить вручную). По просьбе пользователя
  удалены четыре временные папки от прошлых прогонов.

## Гейты

Код ядра и оболочки не менялся (только `tools/e2e/lib/app.mjs`, одна
строка сообщения). Проверка синтаксиса стенда — `node --check` OK.

## Вопросы пользователю

Q-S5-1…8 в § 12 спеки, у каждого рекомендация.
