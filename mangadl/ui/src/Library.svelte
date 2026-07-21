<script>
  // Библиотека (Ф2): сетка локальных тайтлов → карточка тайтла (скачанные
  // главы, прочитанные помечены, закладки, «Продолжить») → читалка.
  // Источник правды — диск (library_list/library_title сканируют Library/).
  import { invoke, convertFileSrc } from "@tauri-apps/api/core";
  import Reader from "./Reader.svelte";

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
      detail = await invoke("library_title", { outputRoot, dir: t.dir });
    } catch (e) {
      error = String(e);
      current = null;
    }
  }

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
          <button class="card" onclick={() => openTitle(t)}>
            {#if cover(t)}
              <img src={cover(t)} alt="" loading="lazy" />
            {:else}
              <div class="noimg">📚</div>
            {/if}
            <span class="name" title={t.title}>{t.title}</span>
            <span class="muted">{t.chapters} гл.</span>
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
        <span class="muted">прочитано {readCount} из {detail.chapters.length} скачанных</span>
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
        <ul class="list">
          {#each detail.chapters as c, i (c.dir)}
            <li>
              <button class="link" onclick={() => openChapter(i)}>
                <span class="mark">{detail.state.read?.[c.key] ? "✓" : ""}</span>
                {c.dir}
              </button>
              {#if detail.meta?.chapter_sources?.[c.key]}
                <span class="src">{detail.meta.chapter_sources[c.key]}</span>
              {/if}
              <span class="muted pages">{c.pages} стр.</span>
              {#if detail.state.progress?.chapter === c.key}
                <span class="cur">· текущая, стр. {detail.state.progress.page + 1}</span>
              {/if}
            </li>
          {/each}
        </ul>
      {/if}
    {/if}
  </section>
{/if}

<style>
  h2 {
    margin: 0 0 12px;
  }
  .grid {
    display: grid;
    grid-template-columns: repeat(auto-fill, minmax(140px, 1fr));
    gap: 14px;
  }
  .card {
    display: flex;
    flex-direction: column;
    gap: 6px;
    padding: 8px;
    text-align: left;
    background: #1e2028;
  }
  .card img,
  .noimg {
    width: 100%;
    aspect-ratio: 2 / 3;
    object-fit: cover;
    border-radius: 4px;
    background: #14151a;
  }
  .noimg {
    display: flex;
    align-items: center;
    justify-content: center;
    font-size: 40px;
  }
  .name {
    overflow: hidden;
    text-overflow: ellipsis;
    display: -webkit-box;
    -webkit-line-clamp: 2;
    -webkit-box-orient: vertical;
    min-height: 2.4em;
  }
  .detail {
    display: flex;
    flex-direction: column;
    gap: 10px;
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
    color: #cbd0d8;
    font-size: 14px;
  }
  .primary {
    padding: 10px 18px;
    font-size: 15px;
  }
  h4 {
    margin: 10px 0 4px;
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
    min-height: 32px;
  }
  .link {
    background: none;
    border: none;
    padding: 4px 0;
    text-align: left;
    overflow: hidden;
    text-overflow: ellipsis;
    white-space: nowrap;
  }
  .link:hover {
    color: #7aa2f7;
    background: none;
  }
  .mark {
    display: inline-block;
    width: 18px;
    color: #9ece6a;
  }
  .x {
    padding: 2px 8px;
  }
  .pages {
    white-space: nowrap;
  }
  .src {
    color: #9aa0ab;
    font-size: 12px;
    border: 1px solid #3d404d;
    border-radius: 4px;
    padding: 0 6px;
    white-space: nowrap;
  }
  .cur {
    color: #7aa2f7;
    white-space: nowrap;
    font-size: 13px;
  }
  .muted {
    color: #9aa0ab;
  }
  .err {
    color: #f7768e;
  }
</style>
