<script>
  // Библиотека (Ф2): сетка локальных тайтлов → карточка тайтла (скачанные
  // главы, прочитанные помечены, закладки, «Продолжить») → читалка.
  // Источник правды — диск (library_list/library_title сканируют Library/).
  import { invoke, convertFileSrc } from "@tauri-apps/api/core";
  import Reader from "./Reader.svelte";
  import { backCloses } from "./back.js";

  let { outputRoot, open = null, onconsumed = () => {} } = $props();

  let titles = $state(null); // null = скан идёт
  let error = $state("");
  let current = $state(null); // выбранный тайтл (элемент library_list)
  let detail = $state(null); // { meta, state, chapters }
  let reading = $state(null); // { index, page } — открытая читалка

  async function load() {
    error = "";
    titles = null;
    try {
      titles = await invoke("library_list", { outputRoot });
    } catch (e) {
      error = String(e);
      titles = [];
    }
  }
  $effect(() => {
    outputRoot;
    load();
  });

  // Переход из Кабинета: открыть тайтл, resume — сразу в читалку с позиции.
  $effect(() => {
    if (open && titles?.length) consumeOpen();
  });
  async function consumeOpen() {
    const t = titles.find((x) => x.dir === open.dir);
    const resume = open.resume;
    onconsumed(); // сразу, чтобы effect не сработал повторно
    if (!t) return;
    await openTitle(t);
    if (resume && detail?.chapters.length) continueReading();
  }

  async function openTitle(t) {
    current = t;
    detail = null;
    error = "";
    try {
      const d = await invoke("library_title", { outputRoot, dir: t.dir });
      // Пока грузили, открыт другой тайтл (или карточка закрыта) —
      // поздний ответ не должен подменить его главы своими.
      if (current !== t) return;
      detail = d;
    } catch (e) {
      if (current !== t) return;
      error = String(e);
      current = null;
    }
  }

  // Android: «Назад» из карточки тайтла возвращает к сетке.
  $effect(() => {
    if (current) return backCloses(closeTitle);
  });

  function closeTitle() {
    current = null;
    detail = null;
  }

  function cover(t) {
    if (t.cover_url) return t.cover_url;
    if (t.cover_page) return convertFileSrc(t.cover_page);
    return "";
  }

  function openChapter(index, page = 0) {
    reading = { index, page };
  }

  function continueReading() {
    const p = detail.state.progress;
    const i = p ? detail.chapters.findIndex((c) => c.key === p.chapter) : -1;
    openChapter(i < 0 ? 0 : i, i < 0 ? 0 : p.page);
  }

  function openBookmark(bm) {
    const i = detail.chapters.findIndex((c) => c.key === bm.chapter);
    if (i >= 0) openChapter(i, bm.page);
  }

  // Тумблер «отслеживать» (Ф3): state_patch с updated_at — merge по свежести.
  async function toggleTracked(e) {
    try {
      detail.state = await invoke("state_patch", {
        outputRoot,
        dir: current.dir,
        patch: {
          tracked: { value: e.target.checked, updated_at: Math.floor(Date.now() / 1000) },
        },
      });
    } catch (err) {
      error = String(err);
    }
  }

  async function removeBookmark(key) {
    try {
      detail.state = await invoke("remove_bookmark", {
        outputRoot,
        dir: current.dir,
        key,
      });
    } catch (e) {
      error = String(e);
    }
  }

  const bookmarks = $derived(
    detail
      ? Object.entries(detail.state.bookmarks ?? {}).map(([key, bm]) => ({ key, ...bm }))
      : [],
  );
  const readCount = $derived(detail ? Object.keys(detail.state.read ?? {}).length : 0);
</script>

{#if reading && detail}
  <Reader
    {outputRoot}
    titleDir={current.dir}
    chapters={detail.chapters}
    startIndex={reading.index}
    startPage={reading.page}
    state={detail.state}
    onpatch={(s) => (detail.state = s)}
    onclose={() => (reading = null)}
  />
{/if}

{#if !current}
  <section>
    <h2>Библиотека</h2>
    {#if error}
      <p class="err">{error}</p>
    {/if}
    {#if titles === null}
      <p class="muted">Сканирую библиотеку…</p>
    {:else if !titles.length}
      <p class="muted">Пока пусто — скачайте что-нибудь во вкладке «Поиск».</p>
    {:else}
      <div class="grid">
        {#each titles as t (t.dir)}
          <button class="card frame" onclick={() => openTitle(t)}>
            <span class="art">
              {#if cover(t)}
                <img src={cover(t)} alt="" loading="lazy" />
              {:else}
                <span class="noimg halftone" aria-hidden="true">漫</span>
              {/if}
              <span class="speedlines" aria-hidden="true"></span>
            </span>
            <span class="corner">{t.chapters ? `${t.chapters} гл.` : "не скачан"}</span>
            <span class="label">
              <span class="name" title={t.title}>{t.title}</span>
            </span>
          </button>
        {/each}
      </div>
    {/if}
  </section>
{:else}
  <section class="detail">
    <header>
      <button onclick={closeTitle}>← Библиотека</button>
      <h2>{current.title}</h2>
    </header>
    {#if error}
      <p class="err">{error}</p>
    {/if}
    {#if !detail}
      <p class="muted">Загружаю…</p>
    {:else}
      <div class="actions">
        <button
          class="primary"
          onclick={continueReading}
          disabled={!detail.chapters.length}
        >
          {detail.state.progress ? "▶ Продолжить" : "▶ Читать"}
        </button>
        <span class="chip {readCount && readCount === detail.chapters.length ? 'ok' : 'info'}">
          прочитано {readCount}/{detail.chapters.length}
        </span>
      </div>
      <label class="track">
        <input
          type="checkbox"
          checked={detail.state.tracked?.value ?? false}
          onchange={toggleTracked}
        />
        отслеживать новые главы (автодокачка)
      </label>

      {#if bookmarks.length}
        <h4>Закладки</h4>
        <ul class="list">
          {#each bookmarks as bm (bm.key)}
            <li>
              <button class="link" onclick={() => openBookmark(bm)}>
                🔖 глава {bm.chapter}, стр. {bm.page + 1}{bm.note ? ` — ${bm.note}` : ""}
              </button>
              <button class="x" title="Удалить закладку" onclick={() => removeBookmark(bm.key)}>✕</button>
            </li>
          {/each}
        </ul>
      {/if}

      <h4>Главы ({detail.chapters.length})</h4>
      {#if !detail.chapters.length}
        <p class="muted">Скачанных глав нет.</p>
      {:else}
        <!-- ponytail: плоский список — сотни глав DOM переживает; VirtualList,
             если библиотека когда-нибудь начнёт тормозить -->
        <ul class="rows">
          {#each detail.chapters as c, i (c.dir)}
            <li class="row" class:read={detail.state.read?.[c.key]}>
              <span class="num">{String(i + 1).padStart(2, "0")}</span>
              <button class="link name" onclick={() => openChapter(i)}>
                <span class="mark">{detail.state.read?.[c.key] ? "✓" : "·"}</span>
                {c.dir}
              </button>
              {#if detail.state.progress?.chapter === c.key}
                <span class="chip info">стр. {detail.state.progress.page + 1}</span>
              {/if}
              {#if detail.meta?.chapter_sources?.[c.key]}
                <span class="src">{detail.meta.chapter_sources[c.key]}</span>
              {/if}
              <span class="num pages">{c.pages} стр.</span>
            </li>
          {/each}
        </ul>
      {/if}
    {/if}
  </section>
{/if}

<style>
  h2 {
    margin: 0 0 14px;
  }
  /* Сетка кадров: обложка = кадр страницы манги */
  .grid {
    display: grid;
    grid-template-columns: repeat(auto-fill, minmax(148px, 1fr));
    gap: var(--gutter);
  }
  .card {
    display: block;
    padding: 0;
    text-align: left;
    background: var(--bg-sunk);
    box-shadow: var(--shadow-hard);
    text-transform: none;
    letter-spacing: 0;
    font-family: var(--body);
    font-weight: 400;
    font-size: 15px;
  }
  /* Только у настоящей мыши: на таче :hover «залипает» после тапа. */
  @media (hover: hover) {
    .card:hover:not(:disabled) {
      background: var(--bg-sunk);
    }
  }
  .art {
    display: block;
    position: relative;
    aspect-ratio: 3 / 4;
    overflow: hidden;
  }
  .art img {
    width: 100%;
    height: 100%;
    object-fit: cover;
    display: block;
    transition: filter 160ms ease;
  }
  .card:hover .art img {
    filter: saturate(1.2) contrast(1.05);
  }
  .noimg {
    display: flex;
    align-items: center;
    justify-content: center;
    width: 100%;
    height: 100%;
    font-family: var(--display);
    font-size: 44px;
    color: var(--fg-dim);
    background-color: var(--bg-panel);
  }
  /* Линии скорости — только на наведении, как эффект в кадре */
  .speedlines {
    position: absolute;
    inset: 0;
    opacity: 0;
    transition: opacity 160ms ease;
    background: repeating-linear-gradient(115deg, rgba(255, 255, 255, 0.42) 0 1px, transparent 1px 9px);
    mix-blend-mode: overlay;
    pointer-events: none;
  }
  .card:hover .speedlines {
    opacity: 1;
  }
  .corner {
    position: absolute;
    top: 0;
    right: 0;
    font-family: var(--mono);
    font-size: 11px;
    background: var(--fg);
    color: var(--bg);
    padding: 1px 6px;
    border-left: var(--border) solid var(--rule);
    border-bottom: var(--border) solid var(--rule);
  }
  .label {
    display: block;
    border-top: var(--border) solid var(--rule);
    background: var(--bg-panel);
    padding: 7px 9px;
  }
  .label .name {
    font-family: var(--display);
    font-stretch: 87.5%;
    font-weight: 700;
    font-size: 14px;
    line-height: 1.2;
    overflow: hidden;
    text-overflow: ellipsis;
    display: -webkit-box;
    -webkit-line-clamp: 2;
    -webkit-box-orient: vertical;
    min-height: 2.4em;
  }

  /* Карточка тайтла */
  .detail {
    display: flex;
    flex-direction: column;
    gap: 12px;
  }
  .detail header {
    display: flex;
    align-items: center;
    gap: 12px;
  }
  .detail h2 {
    margin: 0;
    overflow: hidden;
    text-overflow: ellipsis;
    white-space: nowrap;
  }
  .actions {
    display: flex;
    align-items: center;
    gap: 12px;
  }
  .track {
    display: flex;
    align-items: center;
    gap: 8px;
    font-size: 14px;
  }
  .primary {
    padding: 10px 20px;
    font-size: 14px;
  }
  h4 {
    margin: 8px 0 0;
  }
  .list {
    list-style: none;
    margin: 0;
    padding: 0;
    display: flex;
    flex-direction: column;
    gap: 2px;
  }
  .list li {
    display: flex;
    align-items: center;
    gap: 8px;
    min-height: 30px;
  }
  /* Строки глав — таблица кадра: номер, имя, метки */
  .rows {
    list-style: none;
    margin: 0;
    padding: 0;
    border: var(--border) solid var(--rule);
    background: var(--bg-panel);
  }
  .row {
    display: grid;
    grid-template-columns: 34px minmax(0, 1fr) auto auto auto;
    gap: 10px;
    align-items: center;
    padding: 5px 12px;
    border-bottom: 1px solid var(--rule-soft);
  }
  .row:last-child {
    border-bottom: 0;
  }
  .row:hover {
    background: var(--bg-sunk);
  }
  .row .num {
    font-size: 12px;
    color: var(--fg-dim);
    text-align: right;
  }
  .row.read .link {
    color: var(--fg-dim);
  }
  .link.name {
    min-width: 0;
    overflow: hidden;
    text-overflow: ellipsis;
    white-space: nowrap;
  }
  .mark {
    display: inline-block;
    width: 16px;
    color: var(--ok);
  }
  .x {
    padding: 2px 8px;
    box-shadow: none;
  }
  .pages {
    white-space: nowrap;
    font-size: 12px;
    color: var(--fg-dim);
  }
  .src {
    font-family: var(--mono);
    color: var(--fg-dim);
    font-size: 11px;
    border: 1px solid var(--rule-soft);
    padding: 0 6px;
    white-space: nowrap;
  }

  @media (max-width: 700px) {
    /* Сетка обложек — ровно две колонки: третья на 360px даёт нечитаемые
       подписи, а одна тратит экран. */
    .grid {
      grid-template-columns: repeat(2, 1fr);
      gap: 10px;
    }
    /* Пять колонок в строку главы не влезают: строка становится гибкой,
       имя ужимается, источник уходит — он есть в карточке тайтла. */
    .row {
      display: flex;
      gap: 8px;
      padding: 4px 10px;
    }
    .row .src {
      display: none;
    }
    .link.name {
      flex: 1;
    }
    .detail header {
      flex-wrap: wrap;
    }
    .detail h2 {
      font-size: 18px;
      white-space: normal;
      flex-basis: 100%;
    }
  }
</style>
