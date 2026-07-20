# MangaDL — мультисорс-загрузчик манги

Приложение на **Rust + Tauri 2 + Svelte 5** (Windows + Android): ищет тайтл
сразу по многим сайтам, показывает, где перевод самый актуальный (больше всего
глав), и скачивает оттуда. Код — в каталоге [`mangadl/`](mangadl/).

> Проект начинался как Python/PySide6-загрузчик MangaLib. Python-версия
> выполнила роль эталона паритета при миграции и удалена — актуальна только
> Rust-версия (история — в git).

## Возможности

- **Поиск по всем источникам сразу**: параллельный опрос, группировка одного и
  того же тайтла с разных сайтов, «⭐ лучший» = источник с максимумом
  **уникальных** глав (по паре «том, номер» — три ветки перевода не делают сайт
  «полнее»). Сбой одного сайта не роняет поиск.
- **Выбор источника и ветки перевода**, выбор глав чекбоксами или диапазоном
  (`1-10, 15`), виртуализированный список для длинных тайтлов.
- **Скачка**: `original/` (как на сайте) + `converted/` (JPG) + CBZ обоих
  видов; докачка (пропуск уже скачанных); прогресс по главам/страницам; отмена.
- **Платные и невышедшие главы** помечаются (🔒 Locked / ⏰ Unreleased),
  пропускаются и считаются отдельно — не ломают загрузку остальных.
- **Токены сайтов**: окно логина прямо в приложении (захват JWT из webview),
  ручная вставка Bearer как запасной путь; newmanga — «логин:пароль» (Basic).
  Хранятся локально в `~/.mangalib_downloader/tokens.json`.
- **Устойчивость**: токен-бакет запросов, ретраи 429/5xx с уважением
  `Retry-After`, ретраи обрыва тела ответа, битая страница не роняет главу,
  «грязные» данные API перевариваются.
- **AVIF**: конвертация AVIF→JPG на desktop (фича `avif`, dav1d); на Android —
  сохранение оригинала без конвертации.

## Источники (14)

`mangalib`, `yaoilib`, `hentailib` (*Lib-семейство), `remanga`, `senkuro`,
`inkstory`, `mangahub`, `mangadex`, `readmanga`, `mangabuff`, `newmanga`,
`mangapoisk`, `comx`, `webtoons`.

Статусы, типы API и особенности каждого — в [docs/SITES.md](docs/SITES.md).
`mangahub` (список глав) и `newmanga` (поиск) работают через **headless-мост**
(встроенный webview) — доступно в GUI, не в CLI.

## Запуск (dev)

```bash
cd mangadl
npm --prefix ui install && npm --prefix ui run build   # фронт (первый раз и после правок ui/)
cargo run -p mangadl-tauri                             # GUI
```

QA-панель per-site тестирования (фича `devtools`, входит в dev-сборку):

```powershell
$env:MANGADL_MODE="site-test"; cargo run -p mangadl-tauri   # или Ctrl+Shift+D в окне
```

CLI (поиск и QA-инструменты; скачка глав — в GUI):

```bash
cargo run -p mangadl-cli -- sources                      # реестр и статусы
cargo run -p mangadl-cli -- search "берсерк"             # поиск + выбор лучшего
cargo run -p mangadl-cli -- doctor                       # health-чек всех сайтов (live)
cargo run -p mangadl-cli -- test-source remanga "берсерк" # полный pipeline одного сайта
cargo run -p mangadl-cli -- test-all --verified-only     # pipeline по всем (live)
cargo run -p mangadl-cli -- record senkuro "берсерк"     # снять живые фикстуры
```

Логи: по умолчанию тихо (`warn`, stderr). Подробности —
`RUST_LOG=mangadl_core=debug` (только наш код) или `RUST_LOG=debug`.

## Сборка релиза

**Windows** (exe + NSIS-инсталлер, без QA-панели):

```bash
cd mangadl
npm --prefix ui run build
cargo tauri build --bundles nsis -- --no-default-features
# → target/release/mangadl-tauri.exe
# → target/release/bundle/nsis/MangaDL_*_x64-setup.exe
```

Фронт собирается заранее (`beforeBuildCommand` при бандле ловит чужой CWD).
Флаги cargo — после `--`.

**Android** — тулчейн, две грабли Windows (пробел в пути, симлинк jniLibs) и
пошаговый рецепт: [docs/ANDROID-BUILD.md](docs/ANDROID-BUILD.md).
**AVIF/dav1d** — сборка статической dav1d под MSVC:
[docs/AVIF-BUILD.md](docs/AVIF-BUILD.md).

## Тесты

```bash
cd mangadl
cargo test --workspace          # офлайн: golden-фикстуры, wiremock, IPC-контракт
MANGADL_LIVE=1 cargo test -p mangadl-core --test live_smoke   # живой смоук (опц.)
```

CI: офлайн-гейт на PR (fmt + clippy + build + test + aarch64-check), живая
сеть — в nightly (`test-source`-матрица + `doctor`), падение сайта — сигнал,
не блок PR.

## Статус и бэклог

Работает всё заявленное (14/14 источников по их возможностям, живая скачка
валидных картинок подтверждена). Известные ограничения и хвосты:

- **mangadex**: официальные главы (`externalUrl`, 0 страниц) недоступны —
  лицензия, качаются только фанатские; из некоторых сетей API геоблокирован.
- **comx**: скачка требует логин на сайте; CDN троттлит очень большие
  ZIP-бандлы глав (~20+ МБ) — гигантские главы могут не пройти.
- **newmanga**: поиск только через мост, поэтому источник не участвует
  в «поиске по всем» — открывается адресно.
- **Android**: debug-APK собран; установка на устройство и live-смоук — за
  пользователем. Follow-up: произвольная SAF-папка, foreground-service,
  подписанный release-APK.

## Замечание

Инструмент для личного использования (резервные копии прочитанного,
оффлайн-чтение). Уважай авторские права переводчиков и правообладателей.
