# S5-08 — скачка зависала на Android: часы лимитера (фикс в ядре)

Сессия S5, ветка `v3-s5`, 2026-11-30. Одна точка в ядре — касается и ПК.

## Итог

Скачка на Android изредка вставала навсегда: в серии `download-bg` (40 глав,
приложение сразу свёрнуто) — **4 зависания на ~45 прогонов (~9%)**, и
ещё часть прогонов не успевала докачать за 40 с. После фикса — **0 из 25**,
и все 25 докачали 40 глав за отведённое время.

## Причина

`mangadl-core/src/http.rs`: лимитер запросов `governor::DefaultDirectRateLimiter`
считает время по часам **quanta**, а quanta на x86_64 читает **TSC**
процессора. В виртуалке (эмулятор Android x86_64) TSC между vCPU скачет,
и `until_ready()` вычислял ожидание далеко в будущем: future засыпала, и
таймауты reqwest не помогали — запрос ещё не отправлен.

Как найдено (для повторения):
- процесс здоров: `dumpsys activity processes` — `curProcState=4`
  (FOREGROUND_SERVICE), `isFrozen=false`; сервис на переднем плане;
- нативные стеки с символами: APK без strip (`NO_STRIP=1
  scripts/android-apk.sh`, опция добавлена), `adb root` на эмуляторе
  (образ `google_apis`), `debuggerd -b <pid>` — имя функции в последних
  скобках строки кадра. Все потоки tokio припаркованы, поток сервиса ждёт
  сообщений (UI-канал wry свободен), реактор `mio` ждёт событий;
- за 180 с после остановки запросы не возобновились: это не сетевой
  таймаут, future ждёт пробуждения;
- точка остановки детерминирована (12-й запрос — исчерпан burst) — значит,
  ждёт лимитер.

## Фикс

`Limiter` = `governor::RateLimiter<NotKeyed, InMemoryState,
MonotonicClock, NoOpMiddleware<Instant>>`, конструктор
`direct_with_clock(quota, MonotonicClock)`. Std `Instant` монотонен на всех
платформах; цена — микросекунды на вызов, ниже шума сети. Комментарий в
коде объясняет, почему не quanta. Тест
`http::tests::limiter_waits_about_one_period_after_burst`: burst без
ожидания, дальше около периода (и тип часов закреплён компилятором).

На ПК поведение лимитера не меняется (на железном TSC quanta и Instant
дают одно и то же), но риск того же зависания на виртуалках и странных
ноутбуках снят.

## Грабля для CLAUDE.md (текстом оркестратору)

- `governor` по умолчанию считает время по quanta (TSC на x86_64); в
  виртуалке (эмулятор Android x86_64) TSC скачет между vCPU, и
  `until_ready()` засыпал навсегда — скачка вставала без ошибок. Лимитер —
  только на `MonotonicClock` (`http.rs`).

## Гейты

```text
cargo fmt --all --check                                   — exit 0
cargo clippy --workspace --all-targets -- -D warnings     — exit 0
cargo test --workspace                                    — exit 0, 40 × test result: ok, 0 FAILED
cargo check -p mangadl-tauri --no-default-features        — exit 0
npm --prefix tools/e2e test                               — 2/2
download-bg (воспроизводящая серия), эмулятор             — до: 4 / ~45 зависаний; после: 0 / 25
```

Попутно в этом коммите — ядро стенда для S3: `lib/server.mjs` проверяет, что
порт свободен, до старта (`порт N занят — другой mangadl-server?`) и
засчитывает `/v1/health`, только если жив свой процесс. Раньше свой сервер
падал на bind, health отвечал чужой, и сценарий работал с чужой БД.
