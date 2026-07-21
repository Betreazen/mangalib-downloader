<script>
  // Экран «Поиск»: запрос -> search_all -> карточки
  // сгруппированных тайтлов; «⭐ лучший источник: N глав» + разворот по сайтам.
  import { invoke } from "@tauri-apps/api/core";
  import { bestPerSource } from "./sources.js";

  let { onopen, prefill = null, onconsumed = () => {} } = $props();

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
      autofocus
    />
    <button disabled={busy || !query.trim()}>{busy ? "Ищу…" : "🔎 Найти"}</button>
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
        <article class="card">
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
            <p class="muted">
              найдено на {sites.length} сайт(ах)
              {#if b.chapters_count != null}
                · ⭐ лучший: <b>{b.result.source_id}</b> — {b.chapters_count} гл.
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
    gap: 10px;
  }
  .card {
    display: flex;
    gap: 12px;
    border: 1px solid #2b2d36;
    border-radius: 8px;
    padding: 10px;
    background: #191b22;
  }
  .cover {
    width: 72px;
    height: 100px;
    object-fit: cover;
    border-radius: 6px;
    flex-shrink: 0;
  }
  .body {
    flex: 1;
    min-width: 0;
  }
  h3 {
    margin: 0 0 4px;
  }
  ul {
    margin: 6px 0;
    padding-left: 16px;
    list-style: none;
  }
  .url {
    font-family: monospace;
    font-size: 11px;
    color: #9aa0ab;
    word-break: break-all;
    margin-left: 6px;
  }
  .err {
    color: #f7768e;
  }
  .muted {
    color: #9aa0ab;
  }
</style>
