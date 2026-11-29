<script>
  // Корень приложения: экраны Поиск / Тайтл / Загрузки / Настройки
  // QA-панель — режим site-test или Ctrl+Shift+D
  // в сборке с фичей devtools.
  import { invoke } from "@tauri-apps/api/core";
  import { listen } from "@tauri-apps/api/event";
  import Icon from "./Icon.svelte";
  import { backCloses } from "./back.js";
  import { pct } from "./util.js";
  import QaPanel from "./QaPanel.svelte";
  import Search from "./Search.svelte";
  import Title from "./Title.svelte";
  import Downloads from "./Downloads.svelte";
  import Library from "./Library.svelte";
  import Cabinet from "./Cabinet.svelte";
  import Top100 from "./Top100.svelte";
  import Settings from "./Settings.svelte";

  let bootstrap = $state(null);
  let bootError = $state(""); // сбой app_bootstrap: иначе вечная «Загрузка…»
  let showQa = $state(false);
  let screen = $state("search"); // search | title | library | cabinet | downloads | settings
  let currentTitle = $state(null); // уточнённый AggregatedTitle
  // Очередь загрузок (Ф5, решения №15/16): строго по одной, в памяти.
  let job = $state(null); // активная скачка
  let queue = $state([]); // ожидающие задачи
  let history = $state([]); // завершённые за сессию (свежие сверху)
  let seq = 0; // id задач для ключей и удаления
  let libraryOpen = $state(null); // {dir, resume} — открыть тайтл из Кабинета
  let searchPrefill = $state(null); // {q} — запрос из Топ-100 в Поиск

  // v2: ключ сменён — старые настройки несли другой смысл (CBZ теперь деф. выкл).
  const SETTINGS_KEY = "mangadl.settings.v2";
  // Читаем сохранённое синхронно: $effect записи ниже срабатывает при
  // монтировании, и асинхронная загрузка успела бы прочитать уже дефолты.
  function loadSettings() {
    try {
      return JSON.parse(localStorage.getItem(SETTINGS_KEY) ?? "{}");
    } catch {
      return {}; // битые настройки -> дефолты
    }
  }
  let settings = $state({
    outputRoot: "",
    makeCbz: false,
    skipExisting: true,
    trackerHours: 6, // решение ТЗ №10: проверка каждые N часов, деф. 6
    theme: "dark", // dark = тушь (деф.), light = газетная бумага
    ...loadSettings(),
  });

  // Тема живёт атрибутом на <html> — theme.css переопределяет токены.
  $effect(() => {
    document.documentElement.dataset.theme = settings.theme === "light" ? "light" : "dark";
  });

  invoke("app_bootstrap")
    .then(async (b) => {
      bootstrap = b;
      showQa = b.devtools && b.mode === "site-test";
      if (!settings.outputRoot) {
        settings.outputRoot = await invoke("default_output_dir");
      }
      runTracker(); // решение ТЗ №10: проверка при запуске
    })
    .catch((e) => {
      bootError = String(e);
    });

  // Трекер: ядро отдаёт tracker_check_now, интервал держит фронт (настройки
  // живут здесь же в localStorage); работает, пока приложение открыто.
  async function runTracker() {
    if (!settings.outputRoot) return;
    try {
      await invoke("tracker_check_now", { outputRoot: settings.outputRoot });
    } catch {
      /* «проверка уже идёт» — не ошибка */
    }
  }
  $effect(() => {
    const h = Number(settings.trackerHours) || 6;
    const timer = setInterval(runTracker, h * 3600 * 1000);
    return () => clearInterval(timer);
  });

  function openLibrary(dir, resume) {
    libraryOpen = { dir, resume };
    screen = "library";
  }

  // Клик в Топ-100 -> Поиск с готовым запросом (существующий флоу тайтла).
  function findFromTop(title) {
    currentTitle = null;
    searchPrefill = { q: title };
    screen = "search";
  }

  $effect(() => {
    localStorage.setItem(SETTINGS_KEY, JSON.stringify(settings));
  });

  listen("download://progress", (e) => {
    if (job?.status === "running") job.progress = e.payload;
  });

  function openTitle(t) {
    currentTitle = t;
    screen = "title";
  }

  // Постановка в очередь; воркер берёт по одной (решение №15).
  function enqueue(task) {
    queue.push({ id: ++seq, outputRoot: settings.outputRoot, ...task });
    pump();
  }

  async function pump() {
    if (job || !queue.length) return;
    const t = queue.shift();
    job = { ...t, status: "running", progress: null, report: null, error: null };
    try {
      job.report = await invoke("download_chapters", {
        sourceId: t.sourceId,
        mangaId: t.mangaId,
        mangaTitle: t.title,
        cover: t.cover || null,
        chapters: t.chapters,
        outputRoot: t.outputRoot,
        opts: {
          make_cbz_files: settings.makeCbz,
          skip_existing: settings.skipExisting,
        },
      });
      job.status = "done";
    } catch (e) {
      job.error = String(e);
      job.status = "error";
    }
    history.unshift(job);
    job = null;
    pump(); // отмена активной не рвёт очередь — стартует следующая
  }

  function removeQueued(id) {
    queue = queue.filter((t) => t.id !== id);
  }

  // Пока идёт скачка — не даём экрану гаснуть. На Android погасший экран
  // усыпляет приложение и рвёт скачку; Screen Wake Lock решает основной случай
  // без нативного кода. Он НЕ спасает при сворачивании приложения — для этого
  // нужен foreground-service, то есть плагин Tauri с Kotlin (docs/ANDROID-BUILD.md).
  // Система снимает блокировку при уходе страницы из виду — возвращаем по
  // visibilitychange, иначе после сворачивания и возврата она не восстановится.
  let wakeLock = null;
  async function holdScreen(on) {
    try {
      if (on && !wakeLock) wakeLock = (await navigator.wakeLock?.request("screen")) ?? null;
      else if (!on && wakeLock) {
        await wakeLock.release();
        wakeLock = null;
      }
    } catch {
      /* блокировка недоступна (нет API/отказ системы) — скачка идёт как раньше */
    }
  }
  $effect(() => {
    holdScreen(!!job);
    return () => holdScreen(false);
  });
  $effect(() => {
    const onVis = () => {
      if (document.visibilityState === "visible" && job) {
        wakeLock = null; // система уже сняла свою — просим заново
        holdScreen(true);
      }
    };
    document.addEventListener("visibilitychange", onVis);
    return () => document.removeEventListener("visibilitychange", onVis);
  });

  function startDownload(match, chapters) {
    enqueue({
      title: currentTitle.key_title,
      sourceId: match.result.source_id,
      mangaId: match.result.manga_id,
      cover: match.result.cover || null,
      chapters,
    });
    screen = "downloads";
  }

  function onKeydown(e) {
    if (bootstrap?.devtools && e.ctrlKey && e.shiftKey && e.code === "KeyD") {
      e.preventDefault();
      showQa = !showQa;
    }
  }

  // ---- навигация ------------------------------------------------------
  // Телефон: пять вкладок внизу, под большой палец. Всё остальное
  // (Загрузки, Настройки, тема, QA) — в листе «Ещё»: панель вкладок должна
  // читаться с одного взгляда, а не быть свалкой кнопок.
  const TABS = [
    { id: "search", icon: "search", label: "Поиск" },
    { id: "library", icon: "library", label: "Книги" },
    { id: "cabinet", icon: "cabinet", label: "Кабинет" },
    { id: "top", icon: "top", label: "Топ-100" },
  ];

  let sheet = $state(false); // лист «Ещё» (телефон)

  // «Поиск» и «Тайтл» — одна вкладка: тайтл открыт из поиска.
  const tab = $derived(screen === "title" ? "search" : screen);
  const inMore = $derived(screen === "downloads" || screen === "settings");

  function go(next) {
    sheet = false;
    screen = next === "search" && currentTitle ? "title" : next;
  }

  // Android: «Назад» сначала сворачивает лист «Ещё», затем уводит с экрана
  // тайтла в поиск — и только потом закрывает приложение.
  $effect(() => {
    if (sheet) return backCloses(() => (sheet = false));
  });
  $effect(() => {
    if (screen === "title") return backCloses(() => (screen = "search"));
  });

</script>

<svelte:window onkeydown={onKeydown} />

{#if bootstrap === null}
  {#if bootError}
    <p class="err center">Приложение не запустилось: {bootError}</p>
    <p class="center"><button onclick={() => location.reload()}>Повторить</button></p>
  {:else}
    <p class="muted center">Загрузка…</p>
  {/if}
{:else if showQa}
  <QaPanel sources={bootstrap.sources} onclose={() => (showQa = false)} />
{:else}
  <div class="app">
    <nav class="top" aria-label="Разделы">
      <span class="brand"><i aria-hidden="true">漫</i> MangaDL</span>
      <button class:active={screen === "search" || screen === "title"} onclick={() => (screen = currentTitle ? "title" : "search")}>
        Поиск
      </button>
      <button class:active={screen === "library"} onclick={() => (screen = "library")}>
        Библиотека
      </button>
      <button class:active={screen === "cabinet"} onclick={() => (screen = "cabinet")}>
        Кабинет
      </button>
      <button class:active={screen === "top"} onclick={() => (screen = "top")}>
        Топ-100
      </button>
      <button class:active={screen === "downloads"} onclick={() => (screen = "downloads")}>
        Загрузки
        {#if job}<span class="badge">идёт</span>{/if}
        {#if queue.length}<span class="badge">+{queue.length}</span>{/if}
      </button>
      <button class:active={screen === "settings"} onclick={() => (screen = "settings")}>
        Настройки
      </button>
      <span class="tail">
        <button
          class="icon"
          title={settings.theme === "light" ? "Тёмная тема (тушь)" : "Светлая тема (бумага)"}
          aria-label="Переключить тему"
          onclick={() => (settings.theme = settings.theme === "light" ? "dark" : "light")}
        >{settings.theme === "light" ? "◑" : "◐"}</button>
        {#if bootstrap.devtools}
          <button class="icon" title="QA-панель (Ctrl+Shift+D)" onclick={() => (showQa = true)}>🧪</button>
        {/if}
      </span>
    </nav>

    <main>
      {#if screen === "search"}
        <Search
          onopen={openTitle}
          prefill={searchPrefill}
          onconsumed={() => (searchPrefill = null)}
        />
      {:else if screen === "title" && currentTitle}
        {#key currentTitle}
          <Title
            title={currentTitle}
            onback={() => (screen = "search")}
            onstart={startDownload}
          />
        {/key}
      {:else if screen === "library"}
        <Library
          outputRoot={settings.outputRoot}
          open={libraryOpen}
          onconsumed={() => (libraryOpen = null)}
        />
      {:else if screen === "cabinet"}
        <Cabinet
          outputRoot={settings.outputRoot}
          onopen={openLibrary}
          onenqueue={enqueue}
          desktop={bootstrap.desktop}
        />
      {:else if screen === "top"}
        <Top100 onfind={findFromTop} />
      {:else if screen === "downloads"}
        <Downloads {job} {queue} {history} onremove={removeQueued} desktop={bootstrap.desktop} />
      {:else if screen === "settings"}
        <Settings
          {settings}
          sources={bootstrap.sources}
          devtools={bootstrap.devtools}
          desktop={bootstrap.desktop}
        />
      {/if}
    </main>

    <!-- ── Телефон: полоса активной скачки + панель вкладок ─────────────── -->
    {#if job}
      {@const p = job.progress}
      <button class="jobstrip" onclick={() => go("downloads")}>
        <i style="width:{pct(p?.pages_done ?? 0, p?.pages_total ?? 0)}%"></i>
        <span class="jname">{job.title}</span>
        <span class="jnum">
          {p?.chapters_done ?? 0}/{p?.chapters_total ?? "?"} гл.
          {#if queue.length}· +{queue.length}{/if}
        </span>
      </button>
    {/if}

    <nav class="tabs" aria-label="Разделы">
      {#each TABS as t (t.id)}
        <button class:active={tab === t.id} aria-current={tab === t.id ? "page" : undefined} onclick={() => go(t.id)}>
          <Icon name={t.icon} />
          <span>{t.label}</span>
        </button>
      {/each}
      <button class:active={inMore} aria-expanded={sheet} onclick={() => (sheet = true)}>
        <Icon name="more" />
        <span>Ещё</span>
        {#if job || queue.length}<i class="dot" aria-hidden="true"></i>{/if}
      </button>
    </nav>

    {#if sheet}
      <!-- svelte-ignore a11y_click_events_have_key_events, a11y_no_static_element_interactions -->
      <div class="scrim" onclick={() => (sheet = false)}></div>
      <div class="sheet" role="dialog" aria-label="Ещё">
        <header>
          <span class="brand"><i aria-hidden="true">漫</i> MangaDL</span>
          <button class="x" aria-label="Закрыть" onclick={() => (sheet = false)}>
            <Icon name="close" size={18} />
          </button>
        </header>
        <button class="item" class:active={screen === "downloads"} onclick={() => go("downloads")}>
          <Icon name="downloads" />
          <span>Загрузки</span>
          {#if job}<span class="badge">идёт</span>{/if}
          {#if queue.length}<span class="badge">+{queue.length}</span>{/if}
        </button>
        <button class="item" class:active={screen === "settings"} onclick={() => go("settings")}>
          <Icon name="settings" />
          <span>Настройки</span>
        </button>
        <button
          class="item"
          onclick={() => (settings.theme = settings.theme === "light" ? "dark" : "light")}
        >
          <span class="glyph" aria-hidden="true">{settings.theme === "light" ? "◑" : "◐"}</span>
          <span>{settings.theme === "light" ? "Тушь (тёмная)" : "Бумага (светлая)"}</span>
        </button>
        {#if bootstrap.devtools}
          <button class="item" onclick={() => { sheet = false; showQa = true; }}>
            <span class="glyph" aria-hidden="true">🧪</span>
            <span>QA-панель</span>
          </button>
        {/if}
      </div>
    {/if}
  </div>
{/if}

<style>
  .app {
    max-width: 1040px;
    margin: 0 auto;
    padding: 0 16px 40px;
  }
  /* Навигация — лента кадров: общая рамка, разделители-«гаттеры».
     Селектор строго по .top: правила ниже (sticky, top) не должны доставать
     до нижней панели вкладок — иначе fixed+top+bottom растягивает её на
     весь экран поверх контента. */
  nav.top {
    display: flex;
    align-items: stretch;
    flex-wrap: wrap;
    border: var(--border) solid var(--rule);
    background: var(--bg-panel);
    margin: 12px 0 18px;
    position: sticky;
    top: 12px;
    z-index: 2;
  }
  .brand {
    display: flex;
    align-items: center;
    gap: 8px;
    font-family: var(--display);
    font-stretch: 75%;
    font-weight: 700;
    text-transform: uppercase;
    letter-spacing: 0.12em;
    padding: 9px 14px;
    background: var(--fg);
    color: var(--bg);
    border-right: var(--border) solid var(--rule);
  }
  .brand i {
    font-style: normal;
    font-size: 17px;
    line-height: 1;
  }
  nav.top button {
    display: flex;
    align-items: center;
    gap: 7px;
    border: 0;
    border-right: 1px solid var(--rule-soft);
    box-shadow: none;
    background: transparent;
    padding: 9px 14px;
  }
  /* Только у настоящей мыши: на таче :hover «залипает» после тапа. */
  @media (hover: hover) {
    nav.top button:hover:not(:disabled) {
      background: var(--bg-sunk);
      transform: none;
      box-shadow: none;
    }
  }
  nav.top button:active:not(:disabled) {
    transform: none;
    box-shadow: none;
  }
  nav.top button.active {
    background: var(--accent);
    color: var(--accent-fg);
  }
  .tail {
    margin-left: auto;
    display: flex;
    border-left: 1px solid var(--rule-soft);
  }
  .tail .icon {
    padding: 9px 12px;
    font-size: 14px;
    border-right: 0;
  }
  .center {
    text-align: center;
    margin-top: 15vh;
  }

  /* ── Мобильная навигация ───────────────────────────────────────────────
     Ниже 700px верхнее меню уходит целиком: шесть кнопок в строку — это
     две-три строки переносов и половина экрана под навигацию. Вместо него
     пять вкладок внизу (зона большого пальца) + лист «Ещё». */
  .tabs,
  .jobstrip,
  .scrim,
  .sheet {
    display: none;
  }

  @media (max-width: 700px) {
    .app {
      padding: 0 10px;
      padding-top: var(--safe-t);
    }
    nav.top {
      display: none;
    }
    main {
      display: block;
      /* место под панель вкладок и жестовую полосу Android */
      padding-bottom: calc(var(--tabbar) + var(--safe-b) + 18px);
      padding-top: 12px;
    }

    .tabs {
      display: grid;
      grid-template-columns: repeat(5, 1fr);
      position: fixed;
      left: 0;
      right: 0;
      bottom: 0;
      z-index: 6;
      background: var(--bg-panel);
      border-top: var(--border) solid var(--rule);
      padding-bottom: var(--safe-b);
    }
    .tabs button {
      position: relative;
      flex-direction: column;
      justify-content: center;
      /* В колоночном flex по горизонтали ровняет align-items, а не
         justify-content: без него иконка и подпись прижимались к краю. */
      align-items: center;
      text-align: center;
      gap: 3px;
      height: var(--tabbar);
      min-height: 0;
      padding: 0 2px;
      border: 0;
      border-right: 1px solid var(--rule-soft);
      box-shadow: none;
      background: transparent;
      color: var(--fg-dim);
      font-size: 9.5px;
      font-stretch: 75%;
      letter-spacing: 0.06em;
      overflow: hidden;
    }
    .tabs button:last-child {
      border-right: 0;
    }
    /* Активная вкладка залита акцентом — тот же приём, что и в меню сверху */
    .tabs button.active {
      background: var(--accent);
      color: var(--accent-fg);
    }
    .tabs .dot {
      position: absolute;
      top: 8px;
      right: calc(50% - 16px);
      width: 7px;
      height: 7px;
      background: var(--accent-2);
      border: 1px solid var(--rule);
    }

    /* Полоса активной скачки: статус виден с любой вкладки, поэтому
       «Загрузки» не обязаны занимать вкладку. Тап — на экран загрузок. */
    .jobstrip {
      display: flex;
      align-items: center;
      gap: 8px;
      position: fixed;
      left: 0;
      right: 0;
      bottom: calc(var(--tabbar) + var(--safe-b));
      z-index: 6;
      min-height: 0;
      height: 32px;
      padding: 0 10px;
      border: 0;
      border-top: 1px solid var(--rule);
      box-shadow: none;
      background: var(--bg-sunk);
      text-transform: none;
      letter-spacing: 0;
      font-family: var(--body);
      font-weight: 400;
      font-size: 12px;
      overflow: hidden;
    }
    .jobstrip i {
      position: absolute;
      left: 0;
      top: 0;
      bottom: 0;
      background: var(--accent);
      opacity: 0.28;
      transition: width 200ms ease;
    }
    .jname {
      position: relative;
      flex: 1;
      min-width: 0;
      overflow: hidden;
      text-overflow: ellipsis;
      white-space: nowrap;
      text-align: left;
    }
    .jnum {
      position: relative;
      font-family: var(--mono);
      font-size: 11px;
      color: var(--fg-dim);
      white-space: nowrap;
    }

    /* Лист «Ещё» */
    .scrim {
      display: block;
      position: fixed;
      inset: 0;
      z-index: 7;
      background: rgba(0, 0, 0, 0.55);
    }
    .sheet {
      display: flex;
      flex-direction: column;
      position: fixed;
      left: 0;
      right: 0;
      bottom: 0;
      z-index: 8;
      background: var(--bg-panel);
      border-top: var(--border) solid var(--rule);
      padding-bottom: calc(var(--safe-b) + 8px);
    }
    .sheet header {
      display: flex;
      align-items: stretch;
      border-bottom: var(--border) solid var(--rule);
    }
    .sheet header .brand {
      flex: 1;
      border-right: 0;
    }
    .sheet .x {
      display: flex;
      align-items: center;
      justify-content: center;
      width: 46px;
      border: 0;
      border-left: var(--border) solid var(--rule);
      box-shadow: none;
      background: transparent;
    }
    .sheet .item {
      display: flex;
      align-items: center;
      gap: 12px;
      border: 0;
      border-bottom: 1px solid var(--rule-soft);
      box-shadow: none;
      background: transparent;
      padding: 14px 16px;
      font-size: 13px;
    }
    .sheet .item.active {
      background: var(--accent);
      color: var(--accent-fg);
    }
    .sheet .glyph {
      width: 22px;
      text-align: center;
      font-size: 15px;
    }
  }
</style>
