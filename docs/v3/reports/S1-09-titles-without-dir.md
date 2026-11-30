# S1-09 — тайтлы без папки на этом ПК (D60)

Сессия S1, ветка `v3-s1`, 2026-11-30. Пробел, который нашла S2 при сверке
приёмки: на ПК-2 не было видно прогресса, закладок, прочитанного и
отслеживания тайтла, скачанного только на ПК-1. Экраны читали состояние по
`dir`, а у такого тайтла на ПК-2 папки нет.

## IPC (формы — `mangadl_sync::ipc`, контракт `d60_uid_shapes_match_frontend`)

| Команда | Аргументы | Ответ |
| --- | --- | --- |
| `state_by_uid` | `{uid}` | `{uid, state: TitleState, meta: {title, cover_url, sources, adult} \| null}`. `state` — та же проекция, что у `state_get`; uid по алиасу, в ответе канонический |
| `titles_without_dir` | `{outputRoot}` | `[{uid, title, cover_url, adult, tracked, progress: Progress \| null, updated_at}]` — тайтлы аккаунта без папки в `outputRoot/Library`, новые сначала (`updated_at` — последняя правка, мс) |
| `state_patch_uid` | `{uid, patch}` | `TitleState` — как `state_patch`, но по uid |
| `remove_bookmark_uid` | `{uid, key}` | `TitleState` (tombstone) |

Без входа все четыре отвечают `not_signed_in`. Формы `state_*` по `dir` не
менялись.

## Задвоение при скачке

После `download_chapters` тайтл, который уже есть в аккаунте с общей
парой (сайт, id), сразу получает в `manga.json` uid аккаунта
(`Account::uid_for_sources` → `Library::set_uid`). Дубля нет даже до синка,
прогресс не отвязывается. Если пары нет, но совпадает название, сервер
склеивает при синке (алиас → `set_uid` по `set_output_root`), как раньше.

## Код

- `mangadl-account/src/remote.rs`: `title_meta`, `state_by_uid`,
  `titles_without(local_uids)`, `uid_for_sources`, `local_uids(&Library)`.
- `mangadl-tauri/src/commands_s1.rs`: четыре команды; `commands.rs::note_download` — uid из аккаунта.
- Тест `mangadl-account/tests/remote_titles.rs`: B скачал тайтл и выставил
  прогресс и отслеживание. На A без папки он виден в `titles_without` и
  `state_by_uid`, правка на A по uid (закладка, снять отслеживание)
  доходит до B. `uid_for_sources` находит тайтл по паре сайта.

## Гейт

`cargo fmt --all`; `cargo clippy -p mangadl-sync -p mangadl-account -p mangadl-tauri --all-targets -- -D warnings` — exit 0; `cargo test -p mangadl-sync -p mangadl-account -p mangadl-tauri` — 0 упавших (новые: `remote_titles`, `d60_uid_shapes_match_frontend`, `s1_commands_are_registered` на 22 команды).
