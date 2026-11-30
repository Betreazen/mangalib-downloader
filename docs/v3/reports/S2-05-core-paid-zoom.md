# S2-05 — `paid` и `zoom` в ядре

Коммит **d18fc01** в `v3-s2` трогает только `mangadl/crates/`. Его можно
влить в `v3` отдельно.

- `ChapterInfo.paid: bool` (`serde(default, skip_serializing_if = Not::not)`):
  у ReManga — `is_paid && !is_bought`, у остальных сайтов `false`
  (платность всплывёт при скачке как `Locked`, как в v2). Тайтл не даёт
  выбрать платную главу.
- `ReaderPrefs.zoom: String` (`serde(default, skip_serializing_if = String::is_empty)`):
  `height | width | 1:1`. state.json v2 читается как раньше, пустой не
  пишется.
- **Точка встраивания в зоне S1:** `mangadl-sync/src/title.rs` переносит
  `zoom` в обе стороны (запись `reader` ↔ `ReaderPrefs`), тест круга
  проекции теперь держит и `zoom`.
- Тесты: `remanga::paid_unless_bought` (не куплена / куплена / нет полей),
  фикстура ReManga без платных, serde `zoom`, контракт `ChapterInfo` с
  `paid`, проекция с `zoom`.

Гейт (`CARGO_BUILD_JOBS=4`): `cargo fmt --check` ✓ · `clippy --workspace
--all-targets -D warnings` ✓ · `cargo test -p mangadl-core -p mangadl-sync`
✓ (0 FAILED) · `cargo test -p mangadl-tauri --test ipc_contract` ✓ (18) ·
`cargo check -p mangadl-tauri --no-default-features` ✓.
