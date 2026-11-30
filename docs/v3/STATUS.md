# v3 — доска статуса

Ведёт оркестратор. Правила — [ORCHESTRATION.md](ORCHESTRATION.md),
отчёты сессий — [reports/](reports/).

**2026-11-30 09:10.** Сессии S1–S5 закрыты: код S1–S4 закончен, S5 закрыт на
эмуляторе (ждёт телефон, § 14 спеки S5). Выпущен **0.3.1** (D64, исправляет
брак 0.3.0 — D63). Дальше — приёмка пользователя.

| Сессия | Итог | Последний отчёт |
| --- | --- | --- |
| S1 | сервер, вход, синк, аккаунт, D60, диагностика сборки | S1-10 |
| S2 | React-фронт, все экраны, D60 | S2-14 |
| S3 | трекер + SSE, деплой tidewill, откат sudo подготовлен | S3-06 / S3-04 |
| S4 | устройства, трей, уведомления, updater, release.ps1 (D63) | S4-04 |
| S5 | Android: плагин, FGS, общая папка, мобильная вёрстка, подпись D62 | S5-12 |

## Ждёт решения пользователя

- **ПРИЁМКА (пользователь):** этот ПК — обновить 0.3.0 → 0.3.1 через приложение (или установщик), ноутбук — 0.3.1 поставлен оркестратором. Идти по `docs/v3/ACCEPTANCE.md`. Баги — оркестратору.
- **Бэкап секретов (пользователю):** скопировать `C:/Users/ampro/.mangadl-secrets/` вне ПК — там ключи подписи updater (D58) и Android (D62), OAuth-секреты. Потеря ключа = нельзя выпустить обновление поверх.

- **Приёмка живого входа (для пользователя, в конце):** `mangadl/scripts/s1-acceptance.ps1`, шаги — docs/v3/S1-SIM.md «Приёмка на tidewill».
- **Для S5 (Android, позже):** Web OAuth client в том же проекте Google (GOOGLE-OAUTH.md §7), его ID — в `MANGADL_GOOGLE_CLIENT_IDS` на tidewill и `MANGADL_GOOGLE_WEB_CLIENT_ID` при сборке APK; Android client с SHA-1 ключа подписи.
- **Ключ подписи updater — готов** (D58): `C:/Users/ampro/.mangadl-secrets/updater.key` (+ .password, .pub); pubkey передан S4.
- Google OAuth client Desktop — **готов и проверен** (проект `mangadl-516216`,
  секрет в `C:/Users/ampro/.mangadl-secrets/google-oauth-desktop.json`).
  Allowlist — `C:/Users/ampro/.mangadl-secrets/allowlist.txt` (D54).
- Q-SRV-1 закрыт (D52): tidewill, домен `193-181-219-218.sslip.io`, sudo выдан.
- Режим auto в окнах S1–S5 — включён пользователем 2026-11-29 20:10.

## Откатить после разработки

- **Временный sudo на tidewill** (выдан 2026-11-29 20:07):
  `ssh -t tidewill 'sudo rm /etc/sudoers.d/90-mangadl-temp && sudo -k'`
  Постоянно (поставил пользователь 2026-11-30 00:48, проверено; остаётся после отката): `/etc/sudoers.d/91-mangadl-status` → только root-обёртка `/usr/local/sbin/mangadl-status` (чтение: admin tracker/health/users, journalctl --no-pager). Удалить: `sudo rm /etc/sudoers.d/91-mangadl-status /usr/local/sbin/mangadl-status`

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
- 2026-11-30 — S1-04/05 (52735a1, конфликты с S4-02 сведены оркестратором), S3-04 (981b256), S2-07 bytes + disk_free (fb438bd). Сервер на tidewill выкачен с devices/update (S3, 21:23 UTC).
- 2026-11-30 — гейт v3 зелёный (36 наборов); S5-04 мобильный плагин (0e4bcd0).
- 2026-11-30 — S1-05 итог (adafc47). Сервер на tidewill = v3 @ 5739692 (выкачен из git archive, 22:23 UTC).
- 2026-11-30 — гейт v3 зелёный после S4-03 (40 наборов); S3-06, S1-07, S5 close()+regress (ee61027).
- 2026-11-30 — **React-фронт S2 влит в v3** (11f692f, этапы A–G, Svelte удалён); синк ника S1; правки S4 (pubkey D58).
- 2026-11-30 — S1-09 D60, S2 фронт D60, S5-08 часы лимитера, S4 версия 0.3.0 + release -Publish, S3 откат sudo (66bc549). Сервер tidewill = add2f38.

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
