# Выпуск версии MangaDL (только админ)

Обновления раздаёт `mangadl-server`: `/v1/update/latest.json` и
`/v1/update/files/…` из каталога релизов. Внутри каталога лежат
`latest.json` и `files/`. Клиент проверяет обновления через 10 с после
запуска, потом раз в сутки и по кнопке «О программе → Проверить
обновления» (спека S4 §9). Маршрут работает без входа и без проверки
версии.

Сервер — tidewill, домен пока `193-181-219-218.sslip.io` (D52). Каталог
релизов там — `/var/lib/mangadl/releases` (WorkingDirectory сервиса +
`releases`, владелец `mangadl`). Домен — параметр скрипта (`-Endpoint`): при
смене домена новую сборку выпускают с новым адресом, а старые клиенты
получают её по старому, пока он жив.

## Ключ подписи (D58)

Создан 2026-11-30 у пользователя на ПК, вне репозитория, в
`C:\Users\<пользователь>\.mangadl-secrets\`: `updater.key` (приватный),
`updater.key.password` (пароль), `updater.key.pub` (открытый). Доступ к папке
есть только у пользователя. Приватный ключ и пароль не попадают в
репозиторий, на сервер, в бэкапы и в логи. Потеря ключа = клиенты больше не
примут обновления (придётся раздать установщик вручную).

Открытый ключ вшит в `plugins.updater.pubkey` в
`mangadl/crates/mangadl-tauri/tauri.conf.json`. Стендовые прогоны
(`installed-e2e.ps1`, `release-rc.ps1`) подписывают временным ключом и
подменяют pubkey своим `--config`.

## Выпуск

1. Поднять `workspace.package.version` в `mangadl/Cargo.toml`. Это одна
   версия на всё: приложение, `X-MangaDL-Version`, манифест. Закоммитить.
2. Собрать и подписать (PowerShell):

   ```powershell
   ./mangadl/scripts/release.ps1 -Notes "что нового" -Publish
   ```

   По умолчанию скрипт берёт ключ, пароль и открытый ключ из
   `~/.mangadl-secrets/updater.key*` (параметры `-KeyPath`, `-PasswordFile`,
   `-PubKeyFile`), а endpoint — `https://193-181-219-218.sslip.io/v1/update/latest.json`
   (`-Endpoint`). Если задан env `TAURI_SIGNING_PRIVATE_KEY`, берётся он.
   Скрипт собирает NSIS без devtools, подписывает его и пишет
   `mangadl/target/release-publish/latest.json` и
   `files/MangaDL_<версия>_x64-setup.exe` (+ `.sig`). Выставленный им env
   ключа в конце убирается.
3. **Выкладка на tidewill** — тот же запуск с `-Publish` (или отдельно:
   `release.ps1 -SkipBuild -Publish` — выложить уже собранное, ключ не
   нужен). Каталог принадлежит `mangadl`, поэтому скрипт копирует файлы в
   `~/mangadl-release` и ставит их `sudo install`: сначала установщик и
   подпись, потом `latest.json`. Затем проверяет снаружи, что сервер отдаёт
   новую версию и установщик доступен по URL, и пишет в лог
   «Опубликовано, latest.json = <версия>». Если sudo без пароля нет — то же
   вручную:

   ```powershell
   $v = "<версия>"; $rel = "mangadl/target/release-publish"
   ssh tidewill "mkdir -p ~/mangadl-release"
   scp "$rel/files/MangaDL_$($v)_x64-setup.exe" "$rel/files/MangaDL_$($v)_x64-setup.exe.sig" "$rel/latest.json" tidewill:~/mangadl-release/
   ssh tidewill "sudo install -D -o mangadl -g mangadl -m 644 -t /var/lib/mangadl/releases/files ~/mangadl-release/MangaDL_$($v)_x64-setup.exe ~/mangadl-release/MangaDL_$($v)_x64-setup.exe.sig && sudo install -o mangadl -g mangadl -m 644 ~/mangadl-release/latest.json /var/lib/mangadl/releases/latest.json"
   ```

4. Проверить снаружи:
   `curl https://193-181-219-218.sslip.io/v1/update/latest.json` → новая
   версия; затем «О программе → Проверить обновления» на любом ПК.

## Минимальная версия клиента

`mangadl-server admin min-client <версия>` поднимать **только после**
публикации этой версии. Иначе старые клиенты получат `426`, а обновиться им
будет не на что. `/v1/update/*` работает без входа и без проверки версии,
поэтому `426` обновлению не мешает.

## Откат

Updater ставит только версию выше текущей. Откат = выпустить следующую
версию (например, 0.3.1) со старым кодом. Предыдущий установщик остаётся в
`files/`, и вернуть на него `latest.json` нельзя: клиенты с более новой
версией его проигнорируют.

## Первая установка у друга

У установщика нет сертификата Authenticode, поэтому SmartScreen покажет
«Windows защитил ваш компьютер» → «Подробнее» → «Выполнить в любом случае».
Обновления через приложение это окно не вызывают.

## Проверка без настоящего ключа

`mangadl/tools/e2e/installed-e2e.ps1` собирает две E2E-версии (0.0.1 и
0.0.2) с временным ключом, ставит первую и обновляет её до второй с
локального сервера. Сборка идёт со своим `identifier`
(`dev.mangadl.app.e2e`), поэтому настоящую установку не задевает.
Проверено 2026-11-30: тост, отказ битой подписи, обновление в один клик.
