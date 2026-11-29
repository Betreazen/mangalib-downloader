# v3 — доска статуса

Ведёт оркестратор. Правила — [ORCHESTRATION.md](ORCHESTRATION.md),
отчёты сессий — [reports/](reports/) в ветках сессий.

| Сессия | Сейчас | Ждёт | Последний отчёт |
| --- | --- | --- | --- |
| S1 | задачи 1–3: `mangadl-sync` + каркас сервера (→ S1-02) | — | S1-01 план (принят, D49) |
| S2 | этап A: каркас, токены, фейк IPC, Главная, `adult` в ядре | — | S2-01 спека (одобрена, D44) |
| S3 | адаптеры (S3-03) → deploy/ → трекер и SSE | S1 каркас — для модулей tracker/events | S3-02 спека (одобрена, D53) |
| S4 | план S4 → инвентарь, трей, уведомления, updater-клиент | S1 каркас — для серверной части | S4-01 спека (одобрена, D46) |
| S5 | подэтап 3: стенд для S4, стенд на эмуляторе, спайки Android | S1 клиент синка — для device-sim | S5-02 спека (одобрена, D48) |

## Ждёт решения пользователя

- Google OAuth client Desktop — **готов и проверен** (проект `mangadl-516216`,
  секрет в `C:/Users/ampro/.mangadl-secrets/google-oauth-desktop.json`).
  Allowlist — `C:/Users/ampro/.mangadl-secrets/allowlist.txt` (D54).
- Q-SRV-1 закрыт (D52): tidewill, домен `193-181-219-218.sslip.io`, sudo выдан.
- Режим auto в окнах S1–S5 (Shift+Tab) — включить может только пользователь.

## Откатить после разработки

- **Временный sudo на tidewill** (выдан 2026-11-29 20:07):
  `ssh -t tidewill 'sudo rm /etc/sudoers.d/90-mangadl-temp && sudo -k'`

## Журнал слияний в `v3`

- 2026-11-29 — ветка `v3` от `main` (f53d1b2), документ оркестрации.
- 2026-11-29 — S5-01 стенд E2E (`tools/e2e`, `MANGADL_HOME`, mock-источник), 3b680aa.
