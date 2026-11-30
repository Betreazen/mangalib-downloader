# S3-06. Сквозной E2E трекера на .exe, хвост D33 (covered), документация

Сессия S3, ветка `v3-s3`, 2026-11-30.

## 1. Сквозной E2E — `tools/e2e/scenarios/tracker-gui.mjs`

`.exe` (вшитый фронт, `build.mjs`) + локальный `mangadl-server` (8788,
`MANGADL_E2E_MOCK`, тик 300 мс, интервал 1.5 с) + mock-сайт стенда.

1. Дом экземпляра с выполненным входом (dev-сессия), в `Library/` — тайтл
   `manga.json {sources: {mock: trk-1}}` и `state.json {tracked: true}`;
   `import_v2_apply` → `sync_now` → outbox пуст.
2. В WebView слушатель `tracker://hints` (`plugin:event|listen`).
3. Сервер сделал базовую запись `tracker` (`count 2, new []`); приложение
   синкнулось — подсказки нет (первая встреча / пустой `new`).
4. Mock выпускает главу 3 → серверный трекер → SSE → приложение **само**
   синкается (без `sync_now`) → событие:

```json
{"uid":"01a229b4-…","source_id":"mock","manga_id":"trk-1","new":["1-3"]}
```

`node tools/e2e/run.mjs tracker-gui --port 9223` — **OK 4/4**, шаг 4 —
1.6 с от выпуска главы до события в WebView. Протокольный `tracker` (без
GUI) — OK 4/4 повторно.

Цепочка проверена целиком: подписка из синка → дедуп-цель → опрос mock-сайта
→ `write_as_server` → `Event::RecordsChanged` → `/v1/events` →
`events::listen` → `sync_soon` → `take_hints` → `tracker://hints`.

## 2. Хвост D33: «серверу недоступен → клиенты подхватывают»

`mangadl-account/tests/tracker_covered.rs` — живая цепочка без моков
протокола: `TestServer` с модулем трекера, настоящий `tracker::tick`,
фейковый сайт со сменой 429/ok, клиентский `fetch_status` → `covered()`:

| Шаг | covered |
| --- | --- |
| цель создана, сайт ещё не опрошен | ∅ — клиент проверяет сам |
| удачный опрос | {s1} — проверяет сервер |
| 3 × 429 → `down` | ∅ — снова клиенты (D15/D33) |
| +7 ч, проба удалась → `ok` | {s1} |

Правка в зоне S1: `mangadl-account/Cargo.toml` — только dev-зависимость
`async-trait = "0.1"` (фейковый `MangaSource` в этом тесте); в обычную
сборку крейта ничего не добавлено. `Cargo.lock` — та же строка.

## 3. Документация

- `docs/ARCHITECTURE.md` — раздел **«Серверный трекер и SSE — as-built
  (S3)»**: путь новой главы, сервер (tracker/, events), клиент (events,
  tracker_hints, covered, AccountHub), проверки, деплой. Пункты S3 в
  разделе каркаса сервера заменены ссылкой на него.
- `docs/v3/README.md` — статус S3 (готово, сервер на tidewill), строка
  спеки S3 в таблице документов, Q-SRV-1 закрыт (D52).
- `tools/e2e/README.md` — сценарий `tracker-gui`.

## 4. Гейт

Полный, `CARGO_BUILD_JOBS=4`:

- `cargo fmt --all --check` — OK;
- `cargo clippy --workspace --all-targets -- -D warnings` — 0;
- `cargo test --workspace` — **352 passed, 0 failed** (40 бинарей);
- `cargo check -p mangadl-tauri --no-default-features` — 0.

E2E: `tracker-gui` 4/4, `tracker` 4/4 (CDP 9223, сервер 8788).

## Итог S3

Сделано по спеке S3 целиком: замер серверов (S3-01), спека (S3-02),
`tracker.rs` для S4 + адаптеры + серверный трекер и SSE + боевой деплой
(S3-03), D55 + E2E протокола + мониторинг + выкатка S4 (S3-04), клиент SSE и
подсказки + выкатка S1-04/05 (S3-05), сквозной E2E и covered (S3-06).
Осталось за соседями: S4 подключает `tracker://hints` к `decide` и
уведомлениям и `covered` к клиентскому таймеру; S2 — лента «Вышли новые
главы». Сервер на tidewill — ревизия v3 5739692; следующая выкатка — по
команде оркестратора из проверенной ревизии.
