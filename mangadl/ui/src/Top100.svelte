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
          <span class="place" class:top3={i < 3}>{String(i + 1).padStart(2, "0")}</span>
          {#if t.cover}
            <img src={t.cover} alt="" loading="lazy" />
          {:else}
            <span class="noimg halftone" aria-hidden="true">漫</span>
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
  .list {
    border: var(--border) solid var(--rule);
    background: var(--bg-panel);
    gap: 0;
  }
  .list li {
    display: flex;
    align-items: center;
    gap: 12px;
    padding: 7px 12px 7px 8px;
    border-bottom: 1px solid var(--rule-soft);
  }
  .list li:last-child {
    border-bottom: 0;
  }
  /* Только у настоящей мыши: на таче :hover «залипает» после тапа. */
  @media (hover: hover) {
    .list li:hover {
      background: var(--bg-sunk);
    }
  }
  /* Ранг — самая крупная цифра строки: место читается первым */
  .place {
    width: 46px;
    text-align: right;
    font-family: var(--display);
    font-stretch: 75%;
    font-weight: 700;
    font-size: 26px;
    line-height: 1;
    font-variant-numeric: tabular-nums;
    color: var(--fg-dim);
    flex: none;
  }
  .place.top3 {
    color: var(--accent-2);
  }
  img,
  .noimg {
    width: 44px;
    height: 62px;
    object-fit: cover;
    border: 1.5px solid var(--rule);
    background: var(--bg-sunk);
    flex: none;
    display: flex;
    align-items: center;
    justify-content: center;
    font-family: var(--display);
    color: var(--fg-dim);
  }
  .info {
    display: flex;
    flex-direction: column;
    gap: 3px;
    min-width: 0;
    flex: 1;
  }
  .link {
    padding: 0;
    font-family: var(--display);
    font-stretch: 87.5%;
    font-weight: 700;
    font-size: 15px;
    overflow: hidden;
    text-overflow: ellipsis;
    white-space: nowrap;
  }
  .sites {
    display: flex;
    gap: 6px;
    flex-wrap: wrap;
  }
  .score {
    font-family: var(--mono);
    font-variant-numeric: tabular-nums;
    font-size: 17px;
    color: var(--fg);
    flex: none;
  }
  .warn {
    font-size: 13px;
    margin: 0;
  }

  @media (max-width: 700px) {
    /* Место и обложка ужимаются — название должно получить ширину. */
    .list li {
      gap: 8px;
      padding: 6px 8px;
    }
    .place {
      width: 28px;
      font-size: 19px;
    }
    img,
    .noimg {
      width: 34px;
      height: 48px;
    }
    .link {
      white-space: normal;
      font-size: 14px;
    }
    .score {
      font-size: 14px;
    }
  }
</style>
