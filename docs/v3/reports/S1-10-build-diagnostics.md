# S1-10 — диагностика сборки: сервер и Google client ID

Сессия S1, ветка `v3-s1`, 2026-11-30. Баг 0.3.0 у пользователя: «сборка без
MANGADL_GOOGLE_CLIENT_ID — вход через Google недоступен», сервер по умолчанию
`127.0.0.1:8787`. Release.ps1 не выставлял env для `option_env!`, а
rc-tidewill передавал `MANGADL_SERVER` через env процесса и до кнопки входа
не доходил. Release.ps1 чинит S4. Здесь — как такую сборку увидеть.

## IPC

`auth_status` получил два поля (секретов нет):

- `server_source`: `env` (env процесса) | `built` (вшит при сборке) | `default` (127.0.0.1);
- `google_configured`: в сборке или env есть Google client ID. На ПК это
  desktop-клиент, на телефоне — Web client ID.

Контракт: `s1_shapes_match_frontend`. Тип `AuthStatus` в `ui/src/ipc/types.ts` и фейк дополнены.

## Лог

Если ID нет, `auth_login` пишет в mangadl.log `error` со способом
собрать релиз правильно. Это `scripts/release.ps1`: он вшивает
`MANGADL_GOOGLE_CLIENT_ID/_SECRET`, `MANGADL_GOOGLE_WEB_CLIENT_ID` (APK) и
`MANGADL_SERVER` из `~/.mangadl-secrets`. Проверка — `auth_status`. Текст в
окне прежний.

## Стенд

`rc-tidewill` запускает релизный exe с пустыми `MANGADL_SERVER`,
`MANGADL_GOOGLE_CLIENT_ID` и `_SECRET`. Пустые значения перекрывают
унаследованные env. Шаг «Без env: сервер и Google client ID вшиты в сборку»
требует `server = https://193-181-219-218.sslip.io`, `server_source = built`
и `google_configured = true`. На сборке 0.3.0 он падает, это и есть баг.

## Гейт

`cargo fmt --all`; `cargo clippy -p mangadl-sync -p mangadl-tauri --all-targets -- -D warnings`;
`cargo test -p mangadl-sync -p mangadl-tauri`; `cargo check -p mangadl-tauri --no-default-features`; `tsc --noEmit` в ui.
