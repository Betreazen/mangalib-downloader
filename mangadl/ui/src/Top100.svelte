<script>
  // Топ-100 (Ф4): кэш мгновенно (top_get), фоновое обновление при возрасте
  // >24ч + кнопка (top_refresh). Клик по строке — существующий флоу тайтла:
  // поиск по названию -> карточка -> скачивание.
  import { invoke } from "@tauri-apps/api/core";
  import { onMount } from "svelte";

  let { onfind } = $props(); // onfind(title) -> экран Поиска с запросом

  let cache = $state(null); // TopCache | null
  let busy = $state(false);
  let error = $state("");

  const DAY_SECS = 24 * 3600;

  async function refresh() {
    if (busy) return;
    busy = true;
    error = "";
    try {
      cache = await invoke("top_refresh");
    } catch (e) {
      error = String(e);
    } finally {
      busy = false;
    }
  }

  onMount(async () => {
    try {
      cache = await invoke("top_get");
    } catch {
      cache = null;
    }
    const age = cache ? Date.now() / 1000 - cache.updated_at : Infinity;
    if (age > DAY_SECS) refresh(); // кэш показан, обновляем в фоне
  });

  function fmtVotes(v) {
    return v >= 1000 ? `${(v / 1000).toFixed(v >= 100_000 ? 0 : 1)}k` : String(v);
  }
  function fmtTime(ts) {
    return ts ? new Date(ts * 1000).toLocaleString() : "—";
  }
</script>

<section class="top">
  <header>
    <h2>Топ-100</h2>
    <span class="muted">обновлён: {busy ? "собираю…" : fmtTime(cache?.updated_at)}</span>
    <button onclick={refresh} disabled={busy}>🔄 Обновить</button>
  </header>
  {#if error}<p class="err">{error}</p>{/if}
  {#if cache?.errors?.length}
    <p class="warn">Часть сайтов не ответила: {cache.errors.join("; ")}</p>
  {/if}

  {#if !cache && busy}
    <p class="muted">Собираю каталоги сайтов — первый раз это ~минута…</p>
  {:else if !cache}
    <p class="muted">Кэша ещё нет — нажмите «Обновить».</p>
  {:else}
    <ol class="list">
      {#each cache.entries as t, i (t.norm_title)}
        <li>
          <span class="place">{i + 1}</span>
          {#if t.cover}
            <img src={t.cover} alt="" loading="lazy" />
          {:else}
            <span class="noimg">📚</span>
          {/if}
          <div class="info">
            <button class="link" title="Найти и скачать" onclick={() => onfind(t.title)}>
              {t.title}
            </button>
            <span class="sites">
              {#each Object.entries(t.sites) as [sid, s] (sid)}
                <span class="chip" title={s.url}>
                  {sid} {s.rating10.toFixed(1)}{s.votes ? ` (${fmtVotes(s.votes)})` : ""}
                </span>
              {/each}
            </span>
          </div>
          <span class="score" title="сводный балл (байес, шкала 10)">
            {t.score.toFixed(2)}
          </span>
        </li>
      {/each}
    </ol>
  {/if}
</section>

<style>
  .top {
    display: flex;
    flex-direction: column;
    gap: 10px;
  }
  header {
    display: flex;
    align-items: center;
    gap: 10px;
    flex-wrap: wrap;
  }
  h2 {
    margin: 0;
  }
  .list {
    list-style: none;
    margin: 0;
    padding: 0;
    display: flex;
    flex-direction: column;
    gap: 6px;
  }
  .list li {
    display: flex;
    align-items: center;
    gap: 12px;
    background: #1e2028;
    border-radius: 8px;
    padding: 6px 12px 6px 6px;
  }
  .place {
    width: 34px;
    text-align: center;
    font-weight: 700;
    color: #7aa2f7;
    flex: none;
  }
  img,
  .noimg {
    width: 44px;
    height: 62px;
    object-fit: cover;
    border-radius: 4px;
    background: #14151a;
    flex: none;
    display: flex;
    align-items: center;
    justify-content: center;
  }
  .info {
    display: flex;
    flex-direction: column;
    gap: 3px;
    min-width: 0;
    flex: 1;
  }
  .link {
    background: none;
    border: none;
    padding: 0;
    text-align: left;
    font-weight: 600;
    font-size: 14px;
    overflow: hidden;
    text-overflow: ellipsis;
    white-space: nowrap;
  }
  .link:hover {
    color: #7aa2f7;
    background: none;
  }
  .sites {
    display: flex;
    gap: 6px;
    flex-wrap: wrap;
  }
  .chip {
    color: #9aa0ab;
    font-size: 12px;
    border: 1px solid #3d404d;
    border-radius: 4px;
    padding: 0 6px;
    white-space: nowrap;
  }
  .score {
    font-size: 16px;
    font-weight: 700;
    color: #9ece6a;
    flex: none;
  }
  .muted {
    color: #9aa0ab;
  }
  .err {
    color: #f7768e;
  }
  .warn {
    color: #e0af68;
    font-size: 13px;
    margin: 0;
  }
</style>
