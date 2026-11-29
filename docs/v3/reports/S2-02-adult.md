# S2-02 — поле `adult` в ядре (D14)

Коммит **857580c** в `v3-s2` меняет только `mangadl/crates/` (ядро,
`commands.rs`, тесты). Фронта в нём нет, его можно влить в `v3` отдельно.

## Что сделано

- `SearchResult`, `CatalogEntry`, `TopEntry`, `MangaMeta`:
  `adult: Option<bool>`, `serde(default, skip_serializing_if = "Option::is_none")`.
  Старые JSON (manga.json, кэш топа, фикстуры) читаются без изменений,
  `None` не пишется.
- `SourceMeta.adult` (уходит в `app_bootstrap`): HentaiLib и YaoiLib = `true`.
- Разбор: *Lib — `ageRestriction.id >= 4` (у HentaiLib всегда `true`);
  ReManga — `is_erotic || is_yaoi` (Q-S2-3), без обоих полей `None`.
  У остальных сайтов `None`: метку они не отдают.
- `TopEntry.adult` — `true`, если так сказал хоть один сайт.
- `ensure_title(…, adult)` копит метку: `None < false < true`, поэтому
  `true` не затирается.
- `LibraryTitle.adult` из manga.json, нужен фронту для фильтра «Моё».
- **Точка встраивания в зоне S1:** `download_chapters` получил
  необязательный аргумент `adult` (`Option<bool>`). Старый фронт его не
  шлёт, значит `None`.
- **Для S1:** у `ensure_title` теперь 5 аргументов. При добавлении `uid`
  в `MangaMeta` новое поле `adult` уже есть.

## Гейт

`cargo fmt --check` ✓ · `cargo clippy --workspace --all-targets -- -D warnings` ✓ ·
`cargo test --workspace` ✓ (0 FAILED; новые тесты: serde-совместимость,
*Lib — 3 из 13 в поиске и 33 из 60 в каталоге, HentaiLib целиком,
ReManga — флаги и `None`, топ из двух сайтов, `ensure_title` копит
метку) · `cargo check -p mangadl-tauri --no-default-features` ✓.
