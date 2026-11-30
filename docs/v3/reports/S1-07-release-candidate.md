# S1-07 — релиз-кандидат против tidewill (подготовка)

Сессия S1, ветка `v3-s1`, 2026-11-30. Задача 2 оркестратора: релизная
сборка стартует, видит сервер и не падает. Прогон с фронтом S2 — после его
слияния в `v3`.

## Как гоняется

`pwsh tools/e2e/release-rc.ps1 [-Scenarios …] [-BuildOnly] [-Keep]`:

1. временный ключ подписи в tempdir (D46 / Q-S4-4, удаляется в конце);
2. настоящий `scripts/release.ps1` (S4): `cargo tauri build --bundles nsis --
   --no-default-features`, endpoint обновлений —
   `https://193-181-219-218.sslip.io/v1/update/latest.json`; поверх —
   `tools/e2e/e2e.conf.json` (identifier `dev.mangadl.app.e2e`: настоящая
   установка пользователя не задевается);
3. тихая установка в tempdir, запуск установленного exe под стендом
   (CDP 9221, `MANGADL_HOME` во временной папке, `MANGADL_SERVER` = tidewill);
4. сценарии, затем тихое удаление.

## Сценарии для релизного exe без входа

| Сценарий | Что проверяет | Когда |
| --- | --- | --- |
| `rc-tidewill` (новый, S1) | `/v1/health` с этой машины; `app_bootstrap.devtools = false`; `auth_status` — не вошёл, сервер tidewill; команды аккаунта → `not_signed_in`; v2-пути без входа (`token_sources`, `import_v2_scan`, `list_tokens`); `update_check` ходит на tidewill и не роняет приложение; ошибок страницы нет | сейчас и после S2 |
| `smoke` (S5) | поиск → тайтл → скачка → библиотека → читалка на mock-сайте (mock в релизе работает: не за devtools) | после S2 (селекторы React) |
| `v2-regression` (S5) | прогресс, закладка, пропуск готовых глав, настройки после перезапуска | после S2 |
| `tray` (S4) | трей, закрытие в трей, автозапуск, один экземпляр | после S2 |
| `install` (S4) | тихая установка → запуск → удаление | после S2 |
| `s1-acceptance` до браузера | `scripts/s1-acceptance.ps1` на установленном exe: health, `auth_status` с сервером tidewill; `auth_login` не зовётся (откроет браузер пользователю) | после S2, руками |

Не гоняются: `s1-sync` и `server-smoke` (нужен `MANGADL_DEV` и
`dev-session`, на боевом сервере его нет), `updater`/`notify` (свой
локальный каталог релизов, у S4 — `installed-e2e.ps1`), Android-сценарии.

## Итог прогона на текущем v3 (Svelte-UI, до S2)

Конвейер целиком — **OK**: `release.ps1` (с фиксом TAURI_FRONTEND_PATH, dc85094) собрал релиз с `--no-default-features` (51 мин с нуля, 23 мин повтор при загруженном ПК), подписал временным ключом, установщик `MangaDL_0.1.0_x64-setup.exe` 7,2 МБ; тихая установка в tempdir; **rc-tidewill 7/7**: health с машины, `devtools=false`, `auth_status` (не вошёл, сервер tidewill), 4 команды аккаунта → `not_signed_in`, v2-пути без входа, `update_check` сходил на tidewill без падения, ошибок страницы нет; удаление.

По дороге найдено и исправлено:
- `release.ps1`: tauri-cli брал `tools/e2e/package.json` за фронт → `TAURI_FRONTEND_PATH` (dc85094, зона S4).
- Версии: `tauri 2.12.7` vs `@tauri-apps/api 2.11.1` (Svelte) — сборка отказывается. Решение оркестратора: S2 пинит `~2.12` (у неё было `^2.13`, тоже мимо). Для этого прогона — локальный `--no-save` 2.12.5, в коммит не попало.
- Временный ключ: `-p '""'` в pwsh 7 — пароль из двух кавычек, подпись падала «Wrong password». В `release-rc.ps1` — случайный пароль. **У S4 в `installed-e2e.ps1` та же строка — сообщено.**
