# Деплой сервера MangaDL

Сервер — tidewill (D52), домен — переменная `MANGADL_DOMAIN`, по умолчанию
`193-181-219-218.sslip.io` (TLS выпускает Caddy). Сервис слушает
`127.0.0.1:8788`, наружу его выпускает Caddy сайта rustcraft-web: в его
Caddyfile вставляется блок между маркерами `# mangadl begin/end`.

## Файлы

| Файл | Где работает | Что делает |
| --- | --- | --- |
| `build-linux.sh` | ПК, Docker | статическая musl-сборка в `rust:1-alpine` → `deploy/out/` |
| `deploy.sh` | ПК, Git Bash | сборка → `scp` в `~/mangadl-deploy` → `sudo install.sh` → внешний `curl /v1/health` |
| `install.sh` | сервер, sudo | пользователь `mangadl`, `/opt/mangadl`, `/etc/mangadl/server.env`, юниты, блок Caddy |
| `rollback.sh` | сервер, sudo | откат: `--bin` (прежний бинарь), без флага (снять сервис и блок Caddy), `--purge` (+данные) |
| `mangadl-server.service` | systemd | сервис, песочница `ProtectSystem=strict`, данные в `/var/lib/mangadl` |
| `mangadl-backup.{service,timer}` | systemd | `backup /var/lib/mangadl/backups --keep 14` около 04:15 |
| `Caddyfile.mangadl` | Caddy | шаблон блока, `__MANGADL_DOMAIN__` подставляет `install.sh` |
| `server.env.example` | сервер | шаблон env, секретов в нём нет |
| `mdl-admin` | сервер | `sudo mdl-admin admin users` — CLI с окружением сервиса |
| `status.sh` | ПК | мониторинг (только чтение): health, сервис, `admin tracker`, `admin health`, ошибки журнала за сутки, диск, бэкапы |

## Порядок

```bash
# первый раз и при каждом обновлении
deploy/deploy.sh
# только блок Caddy (например, сменился домен)
MANGADL_DOMAIN=<домен> deploy/deploy.sh caddy
```

Первый `install.sh` создаёт `/etc/mangadl/server.env` из шаблона (0600 root:
systemd читает его до смены пользователя) и сам вписывает пустые
`MANGADL_TOKEN_KEY` (генерирует на сервере) и `MANGADL_GOOGLE_CLIENT_IDS`
(client id передаёт `deploy.sh` из `~/.mangadl-secrets`). Заполненные
значения повторный деплой не трогает.
Allowlist `deploy.sh` добавляет сам (`mdl-admin admin allow`) из
`C:\Users\ampro\.mangadl-secrets\allowlist.txt` (в репозиторий и отчёты не
попадает).

## Caddy rustcraft-web

- В его конфиге `admin off`, у юнита нет `ExecReload`: reload невозможен,
  применяется `systemctl restart rustcraft-web` (~1 с простоя соседа).
- Restart идёт только при изменении блока. Обновление бинаря Caddy не
  трогает.
- Порядок: `caddy validate` нового файла от пользователя rustcraft-web →
  бэкап `Caddyfile.bak-mangadl-<дата>` → запись → restart → `curl
  https://rustcraft-mc.games/`. Если сосед отвечал до правки, а после не
  отвечает, бэкап возвращается сам.
- Журнал всех sudo-действий: `/var/log/mangadl-deploy.log`.

## Проверено (S3-03, 2026-11-29)

Блок Caddy с health-заглушкой (`python3 -m http.server` на 8788): сертификат
Let's Encrypt выпущен, `https://193-181-219-218.sslip.io/v1/health` → 200,
HTTP → HTTPS 308, rustcraft-mc.games → 200, повторный запуск — «без
изменений». Боевой сервис — после сервера S1 (S1-03).

## Обновление бинаря

`deploy/deploy.sh` при каждом запуске:

1. делает бэкап БД **прежним** бинарём (`mdl-admin backup
   /var/lib/mangadl/backups --keep 14`) — новый применил бы свои миграции до
   снимка;
2. сохраняет прежний бинарь как `/opt/mangadl/mangadl-server.prev`;
3. ставит новый, перезапускает юнит, ждёт `/v1/health`. Caddy не трогается.

Откат: `sudo sh ~/mangadl-deploy/rollback.sh --bin` (вернуть `.prev`). Если
новые миграции успели примениться и прежний бинарь с ними не стартует —
остановить сервис и вернуть БД из последнего бэкапа в
`/var/lib/mangadl/backups`.

Раздача обновлений S4: `/var/lib/mangadl/releases` (`MANGADL_RELEASES`,
владелец mangadl), `latest.json` кладёт `scripts/release.ps1`; до первого
релиза — заглушка `{"version":"0.0.0"}`.

## Мониторинг без полного sudo

`deploy/status.sh` всегда показывает внешние проверки (health,
`/v1/update/latest.json`, `/v1/events` → 401), сервис и диск. Трекер, сбои
клиентов, число пользователей и журнал — через обёртку
`/usr/local/sbin/mangadl-status` (без аргументов, только чтение, без
пейджера) по узкому правилу `/etc/sudoers.d/91-mangadl-status`. Ставит
пользователь сам:

```bash
ssh -t tidewill 'sudo MANGADL_DOMAIN=193-181-219-218.sslip.io sh ~/mangadl-deploy/install.sh status'
```

Удалить: `sudo rm /etc/sudoers.d/91-mangadl-status /usr/local/sbin/mangadl-status`.

## Откат временного sudo (конец разработки)

Выполняет пользователь (или оркестратор с его согласия), одной командой —
у sshd на tidewill fail2ban, подключений лучше делать меньше:

```bash
ssh -t tidewill 'sudo rm /etc/sudoers.d/90-mangadl-temp && sudo -k;
  sudo -n true 2>/dev/null && echo "sudo без пароля: ещё есть" || echo "sudo без пароля: нет";
  sudo -n /usr/local/sbin/mangadl-status | head -3'
```

Ожидается «sudo без пароля: нет» и начало отчёта `mangadl-status` (узкое
правило 91 остаётся). После отката:

- `deploy/status.sh` работает как прежде (снаружи + `mangadl-status`);
- `deploy/deploy.sh` тоже работает, но на шаге `install.sh` (`ssh -t`) sudo
  один раз спросит пароль — запускать из интерактивного терминала, не в фоне;
- `rollback.sh` — так же, `ssh -t tidewill 'sudo sh ~/mangadl-deploy/rollback.sh --bin'`.
