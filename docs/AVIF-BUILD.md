# AVIF-декод в mangadl

Дата спайка: 2026-07-18. Статус: **решение зафиксировано.**

## Итог

| Платформа | Решение |
| --- | --- |
| **Desktop (Windows/Linux)** | AVIF→JPEG работает: фича `avif` крейта `mangadl-core` (`image/avif-native` → dav1d). Тест `avif_converts_to_valid_jpeg` зелёный на Windows со статической dav1d 1.5.1 (MSVC, без asm). |
| **Android** | **Fallback: хранить оригинал AVIF без конвертации** (Android и читалки его показывают). Конвертация остаётся опцией той же фичи `avif` — если соберём dav1d под NDK, включим без изменения кода ядра. |

Фича `avif` **выключена по умолчанию**: сборка без неё не требует dav1d вообще
(релизная Android-сборка и обычный `cargo test` ничего не знают про C-либу).
`convert::to_jpeg` формат-агностичен — включение фичи лишь учит `image`
декодировать AVIF.

## Сборка dav1d на Windows (проверенный рецепт)

Ничего системного, кроме VS Build Tools (уже нужны Rust), не требуется:

```powershell
pip install meson ninja          # ninja идёт бинарём в wheel, nasm НЕ нужен
# окружение MSVC (vcvars64), затем:
curl.exe -sLO https://download.videolan.org/pub/videolan/dav1d/1.5.1/dav1d-1.5.1.tar.xz
tar -xf dav1d-1.5.1.tar.xz; cd dav1d-1.5.1
meson setup build --default-library=static --buildtype=release `
  -Denable_asm=false -Denable_tools=false -Denable_tests=false -Denable_examples=false `
  --prefix=C:\dav1d-install
meson install -C build
Copy-Item C:\dav1d-install\lib\libdav1d.a C:\dav1d-install\lib\dav1d.lib  # имя для link.exe
```

Затем тест с фичей (pkg-config не нужен — env-переопределения `system_deps`):

```powershell
$env:SYSTEM_DEPS_DAV1D_NO_PKG_CONFIG = "1"
$env:SYSTEM_DEPS_DAV1D_LIB = "dav1d"
$env:SYSTEM_DEPS_DAV1D_LINK = "static"
$env:SYSTEM_DEPS_DAV1D_SEARCH_NATIVE = "C:\dav1d-install\lib"
$env:SYSTEM_DEPS_DAV1D_INCLUDE = "C:\dav1d-install\include"
cargo test -p mangadl-core --features avif
```

Замечания:
- `-Denable_asm=false` — чтобы не тянуть nasm; для чтения страниц манги
  скорости C-версии более чем достаточно. Захотим asm — поставить nasm и убрать флаг.
- На Linux проще: `apt install libdav1d-dev` и `cargo test --features avif`
  (так делает CI).
- **С 2026-07-21 env-переопределения зашиты в `mangadl/.cargo/config.toml`**
  (`[env] SYSTEM_DEPS_DAV1D_*`) — руками их ставить не нужно; достаточно
  собранной dav1d в `C:\dav1d-install`. Фича `avif` включена в default
  `mangadl-tauri` (desktop); Android-сборка идёт с `--no-default-features`
  и не требует dav1d (fallback-оригинал).

## Android: почему fallback

Сборка dav1d под NDK требует meson-кросфайла + NDK-тулчейна — решаемо, но не
нужно для v1: оригинальный AVIF на Android читается системно. `download.rs` и
так всегда сохраняет оригинал в `original/`; конвертация в `converted/` — это
опциональный дополнительный шаг только там, где доступен декод. Паритет-чеклист
(MIGRATION-PLAN) для Android учитывает оба режима: «конвертация ИЛИ
оригинал-fallback».
