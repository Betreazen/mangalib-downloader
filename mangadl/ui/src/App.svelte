<script>
  // Корень приложения: экраны Поиск / Тайтл / Загрузки / Настройки
  // QA-панель — режим site-test или Ctrl+Shift+D
  // в сборке с фичей devtools.
  import { invoke } from "@tauri-apps/api/core";
  import { listen } from "@tauri-apps/api/event";
  import QaPanel from "./QaPanel.svelte";
  import Search from "./Search.svelte";
  import Title from "./Title.svelte";
  import Downloads from "./Downloads.svelte";
  import Library from "./Library.svelte";
  import Cabinet from "./Cabinet.svelte";
  import Top100 from "./Top100.svelte";
  import Settings from "./Settings.svelte";

  let bootstrap = $state(null);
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
  let settings = $state({
    outputRoot: "",
    makeCbz: false,
    skipExisting: true,
    trackerHours: 6, // решение ТЗ №10: проверка каждые N часов, деф. 6
  });

  invoke("app_bootstrap").then(async (b) => {
    bootstrap = b;
    showQa = b.devtools && b.mode === "site-test";
    try {
      Object.assign(settings, JSON.parse(localStorage.getItem(SETTINGS_KEY) ?? "{}"));
    } catch {
      /* битые настройки -> дефолты */
    }
    if (!settings.outputRoot) {
      settings.outputRoot = await invoke("default_output_dir");
    }
    runTracker(); // решение ТЗ №10: проверка при запуске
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
</script>

<svelte:window onkeydown={onKeydown} />

{#if bootstrap === null}
  <p class="muted center">Загрузка…</p>
{:else if showQa}
  <QaPanel sources={bootstrap.sources} onclose={() => (showQa = false)} />
{:else}
  <div class="app">
    <nav>
      <span class="brand">📚 MangaDL</span>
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
        Загрузки{job ? " ⏳" : ""}{queue.length ? ` +${queue.length}` : ""}
      </button>
      <button class:active={screen === "settings"} onclick={() => (screen = "settings")}>
        Настройки
      </button>
      {#if bootstrap.devtools}
        <button class="qa" title="Ctrl+Shift+D" onclick={() => (showQa = true)}>🧪</button>
      {/if}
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
        <Cabinet outputRoot={settings.outputRoot} onopen={openLibrary} onenqueue={enqueue} />
      {:else if screen === "top"}
        <Top100 onfind={findFromTop} />
      {:else if screen === "downloads"}
        <Downloads {job} {queue} {history} onremove={removeQueued} />
      {:else if screen === "settings"}
        <Settings {settings} sources={bootstrap.sources} devtools={bootstrap.devtools} />
      {/if}
    </main>
  </div>
{/if}

<style>
  :global(body) {
    margin: 0;
    font-family: "Segoe UI", system-ui, sans-serif;
    background: #14151a;
    color: #e6e6e6;
  }
  :global(button) {
    background: #2b2d36;
    color: #e6e6e6;
    border: 1px solid #3d404d;
    border-radius: 6px;
    padding: 6px 14px;
    cursor: pointer;
  }
  :global(button:hover:not(:disabled)) {
    background: #363945;
  }
  :global(button:disabled) {
    opacity: 0.5;
    cursor: default;
  }
  :global(input),
  :global(select) {
    background: #1e2028;
    color: #e6e6e6;
    border: 1px solid #3d404d;
    border-radius: 6px;
    padding: 6px 8px;
  }
  .app {
    max-width: 960px;
    margin: 0 auto;
    padding: 12px 16px 32px;
  }
  nav {
    display: flex;
    align-items: center;
    gap: 8px;
    flex-wrap: wrap;
    padding: 4px 0 12px;
    border-bottom: 1px solid #2b2d36;
    margin-bottom: 14px;
    position: sticky;
    top: 0;
    background: #14151a;
    z-index: 2;
  }
  .brand {
    font-weight: 600;
    margin-right: 8px;
  }
  nav button.active {
    border-color: #7aa2f7;
  }
  .qa {
    margin-left: auto;
  }
  .center {
    text-align: center;
    margin-top: 15vh;
  }
  .muted {
    color: #9aa0ab;
  }
</style>
