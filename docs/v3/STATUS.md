# v3 — доска статуса

Ведёт оркестратор. Правила — [ORCHESTRATION.md](ORCHESTRATION.md),
отчёты сессий — [reports/](reports/) в ветках сессий.

| Сессия | Сейчас | Ждёт | Последний отчёт |
| --- | --- | --- | --- |
| S1 | uid в manga.json → mangadl-account → симулятор → импорт v2 → Tauri | — | S1-03 сервер (влит) |
| S2 | этап F: Wake Lock, клиентский трекер, сценарии стенда на React, удаление legacy; S2-07 ядро | S1-05 (IPC входа + 20–22) для слияния фронта; S4: IPC трея/устройств | S2-08/09 этапы D, E (приняты) |
| S3 | inkstory из поиска (D55) → e2e трекера, мониторинг; клиент SSE | S1-04 mangadl-account | S3-02 спека (одобрена, D53) |
| S4 | installed-e2e (0.0.1→0.0.2), endpoints updater на tidewill | S1-04 — IPC на БД аккаунта, device-sim | S4-02 клиент + /v1/devices, /v1/update (влит) |
| S5 | S5-04: плагин mangadl-mobile на эмуляторе, rusqlite под Android | — | S5-03 стенд S4 + эмулятор (влит) |

## Ждёт решения пользователя

- Google OAuth client Desktop — **готов и проверен** (проект `mangadl-516216`,
  секрет в `C:/Users/ampro/.mangadl-secrets/google-oauth-desktop.json`).
  Allowlist — `C:/Users/ampro/.mangadl-secrets/allowlist.txt` (D54).
- Q-SRV-1 закрыт (D52): tidewill, домен `193-181-219-218.sslip.io`, sudo выдан.
- Режим auto в окнах S1–S5 — включён пользователем 2026-11-29 20:10.

## Откатить после разработки

- **Временный sudo на tidewill** (выдан 2026-11-29 20:07):
  `ssh -t tidewill 'sudo rm /etc/sudoers.d/90-mangadl-temp && sudo -k'`

## Журнал слияний в `v3`

- 2026-11-29 — ветка `v3` от `main` (f53d1b2), документ оркестрации.
- 2026-11-29 — S5-01 стенд E2E (`tools/e2e`, `MANGADL_HOME`, mock-источник), 3b680aa.
- 2026-11-29 — S2-02 `adult` в ядре (D14) + спека S2 (до 48f9e49).
- 2026-11-29 — фикс стыка adult/mock_entry (34a523d); фикс v2: настройки переживают перезапуск (ca136cf, в main — 12704f6).
- 2026-11-29 — S1-02 mangadl-sync + каркас mangadl-server (bbda4ee).
- 2026-11-29 — S1-03 сервер целиком (957eeb4).
- 2026-11-29 — S5-03 стенд для S4 + эмулятор Android + сервер на стенде (5b280d7).
- 2026-11-29 — S2-05 paid/zoom в ядре (cherry-pick d18fc01); S3-03 tracker.rs, адаптеры, модули tracker/events, деплой (6ec9dac). Боевой сервер: https://193-181-219-218.sslip.io
- 2026-11-29 — S4-02 инвентарь, трей, автозапуск, single-instance, уведомления, updater, /v1/devices, /v1/update (3020370).

## Сервер tidewill (ведёт S3)

`https://193-181-219-218.sslip.io`, сервис `mangadl-server` (127.0.0.1:8788,
Caddy rustcraft-web). Свежий снимок — `deploy/status.sh` с ПК (health,
сервис, `admin tracker`, `admin health`, ошибки журнала, диск, бэкапы).

Снимок 2026-11-29 19:50 UTC: сервис active с 19:19:44, рестартов 0;
пользователей 0 (allowlist — 1 адрес, вход ещё никто не делал);
**трекер: целей 0** — опрашивать нечего, пока никто не синкнул tracked-тайтлы;
сбоев клиентов 0; WARN/ERROR в журнале 0; диск 29 ГБ свободно; первый бэкап —
2026-11-30 ≈04:15 UTC.

После отзыва временного sudo `status.sh` перестанет видеть БД и журнал:
нужно узкое правило (только `mdl-admin admin tracker|health|users` и
`journalctl -u mangadl-server`) — решение оркестратора/пользователя.
