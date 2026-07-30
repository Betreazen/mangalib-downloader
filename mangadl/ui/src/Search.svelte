<script>
  // Экран «Поиск»: запрос -> search_all -> карточки
  // сгруппированных тайтлов; «⭐ лучший источник: N глав» + разворот по сайтам.
  import { invoke } from "@tauri-apps/api/core";
  import { bestPerSource } from "./sources.js";

  let { onopen, prefill = null, onconsumed = () => {} } = $props();

  // На телефоне автофокус сразу поднимает клавиатуру и съедает пол-экрана
  // ещё до того, как пользователь решил искать.
  const autofocus = !matchMedia("(pointer: coarse)").matches;

  let query = $state("");
  let busy = $state(false);
  let enriching = $state(null); // key_title уточняемой группы
  let titles = $state(null);
  let errors = $state([]);
  let error = $state("");

  // Один ряд на сайт (без дублей-изданий) — общий с экраном тайтла.
  // bestPerSource принимает МАССИВ matches, а не объект тайтла t.
  function sortedMatches(t) {
    return bestPerSource(t.matches);
  }

  function best(t) {
    return bestPerSource(t.matches)[0];
  }

  // Переход из Топ-100: подставить название и сразу искать (существующий флоу).
  $effect(() => {
    if (prefill?.q) {
      query = prefill.q;
      onconsumed(); // сразу, чтобы effect не сработал повторно
      search();
    }
  });

  async function search() {
    if (!query.trim() || busy) return;
    busy = true;
    error = "";
    titles = null;
    try {
      const resp = await invoke("search_all", { query: query.trim(), sourceIds: null });
      titles = resp.titles;
      errors = resp.errors;
    } catch (e) {
      error = String(e);
    } finally {
      busy = false;
    }
  }

  async function open(t) {
    if (enriching) return;
    enriching = t.key_title;
    error = "";
    try {
      // Досчитываем главы там, где поиск их не отдал (enrich_counts).
      const resp = await invoke("enrich_title", { title: t });
      errors = [...errors, ...resp.errors];
      onopen(resp.title);
    } catch (e) {
      error = String(e);
    } finally {
      enriching = null;
    }
  }
</script>

<section class="search">
  <form
    class="bar"
    onsubmit={(e) => {
      e.preventDefault();
      search();
    }}
  >
    <input
      bind:value={query}
      placeholder="Название тайтла — поиск по всем сайтам…"
      {autofocus}
    />
    <button class="primary" disabled={busy || !query.trim()}>{busy ? "Ищу…" : "Найти"}</button>
  </form>

  {#if error}<p class="err">{error}</p>{/if}
  {#if busy}<p class="muted">Опрашиваю источники…</p>{/if}

  {#if titles !== null}
    {#if titles.length === 0}
      <p class="muted">Ничего не найдено.</p>
    {/if}
    <div class="cards">
      {#each titles as t (t.key_title)}
        {@const sites = sortedMatches(t)}
        {@const b = sites[0]}
        <article class="card panel">
          {#if b.result.cover}
            <img
              class="cover"
              src={b.result.cover}
              alt=""
              loading="lazy"
              onerror={(e) => (e.currentTarget.style.display = "none")}
            />
          {/if}
          <div class="body">
            <h3>{t.key_title}</h3>
            <p class="marks">
              <span class="chip">на {sites.length} сайт(ах)</span>
              {#if b.chapters_count != null}
                <span class="chip info">★ {b.result.source_id} — {b.chapters_count} гл.</span>
              {/if}
            </p>
            <details>
              <summary>По сайтам</summary>
              <ul>
                {#each sites as m (m.result.source_id)}
                  <li>
                    {m === b ? "⭐" : "·"}
                    <b>{m.result.source_id}</b>
                    {m.chapters_count != null ? `${m.chapters_count} гл.` : "?"}
                    <span class="url">{m.result.url}</span>
                  </li>
                {/each}
              </ul>
            </details>
            <button disabled={enriching !== null} onclick={() => open(t)}>
              {enriching === t.key_title ? "Уточняю главы…" : "Открыть →"}
            </button>
          </div>
        </article>
      {/each}
    </div>
    {#if errors.length}
      <details class="src-errors">
        <summary class="muted">Ошибки источников ({errors.length})</summary>
        <ul>
          {#each errors as e, i (i)}
            <li class="muted">· {e.source_id}: {e.message.slice(0, 120)}</li>
          {/each}
        </ul>
      </details>
    {/if}
  {/if}
</section>

<style>
  .search {
    display: flex;
    flex-direction: column;
    gap: 12px;
  }
  .bar {
    display: flex;
    gap: 8px;
  }
  .bar input {
    flex: 1;
  }
  .cards {
    display: flex;
    flex-direction: column;
    gap: var(--gutter);
  }
  .card {
    display: flex;
    gap: 12px;
    box-shadow: var(--shadow-hard);
  }
  .cover {
    width: 76px;
    height: 104px;
    object-fit: cover;
    border: var(--border) solid var(--rule);
    flex-shrink: 0;
  }
  .body {
    flex: 1;
    min-width: 0;
    display: flex;
    flex-direction: column;
    gap: 7px;
    align-items: flex-start;
  }
  h3 {
    margin: 0;
  }
  .marks {
    display: flex;
    gap: 6px;
    flex-wrap: wrap;
    margin: 0;
  }
  ul {
    margin: 4px 0;
    padding-left: 14px;
    list-style: none;
  }
  summary {
    font-family: var(--display);
    font-stretch: 87.5%;
    text-transform: uppercase;
    letter-spacing: 0.1em;
    font-size: 11px;
    color: var(--fg-dim);
    cursor: pointer;
  }
  .url {
    font-family: var(--mono);
    font-size: 11px;
    color: var(--fg-dim);
    word-break: break-all;
    margin-left: 6px;
  }

  @media (max-width: 700px) {
    /* Строка поиска в две строки: поле во всю ширину — набирать удобнее,
       чем в обрезке рядом с кнопкой. */
    .bar {
      flex-wrap: wrap;
    }
    .bar input {
      flex-basis: 100%;
    }
    .bar button {
      flex: 1;
    }
    .card {
      padding: 10px;
    }
    .cover {
      width: 64px;
      height: 88px;
    }
    .body button {
      align-self: stretch;
    }
  }
</style>
