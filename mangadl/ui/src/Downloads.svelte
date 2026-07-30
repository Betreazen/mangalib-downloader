<script>
  // Экран «Загрузки» (Ф5): активная задача с прогрессом + очередь ожидающих
  // (удаляемых) + история сессии с отчётами. Очередью владеет App.svelte.
  import { invoke } from "@tauri-apps/api/core";
  import { pct } from "./util.js";

  let { job, queue = [], history = [], onremove, desktop = true } = $props();

  // Разделитель пути — как в проводнике целевой платформы: на Android
  // обратные слэши выглядели чужеродно (путь там POSIX-овый).
  const joinPath = (root, rel) =>
    desktop ? `${root}\\${rel.replaceAll("/", "\\")}` : `${root}/${rel}`;
</script>

<section class="downloads">
  <h2>Загрузки</h2>
  {#if !job && !queue.length && !history.length}
    <p class="muted">Загрузок пока не было. Найдите тайтл и выберите главы.</p>
  {/if}

  {#if job}
    {@const p = job.progress}
    <div class="active panel">
      <h3>
        {job.title} <span class="src">· {job.sourceId}</span>
      </h3>
      <p class="msg">{p?.message ?? "Начинаю…"}</p>
      <div class="bars">
        <div class="bar">
          <i style="width:{pct(p?.chapters_done ?? 0, p?.chapters_total ?? 0)}%"></i>
          <span>главы {p?.chapters_done ?? 0} / {p?.chapters_total ?? "?"}</span>
        </div>
        <div class="bar">
          <i style="width:{pct(p?.pages_done ?? 0, p?.pages_total ?? 0)}%"></i>
          <span>
            страницы {p?.pages_done ?? 0} / {p?.pages_total ?? "?"} ·
            {pct(p?.pages_done ?? 0, p?.pages_total ?? 0)} %
          </span>
        </div>
      </div>
      <!-- Отмена активной не рвёт очередь — следующая стартует сама (AC Ф5). -->
      <button onclick={() => invoke("cancel_download").catch((e) => alert(`Отмена не прошла: ${e}`))}>
        ✖ Отменить текущую
      </button>
    </div>
  {/if}

  {#if queue.length}
    <h4>В очереди ({queue.length})</h4>
    <ul class="rows">
      {#each queue as t, i (t.id)}
        <li class="row">
          <span class="num">{String(i + 1).padStart(2, "0")}</span>
          <span class="qname">{t.title}</span>
          <span class="src">{t.sourceId}</span>
          <span class="chip">{t.chapters.length} гл.</span>
          <button class="x" title="Убрать из очереди" onclick={() => onremove(t.id)}>✕</button>
        </li>
      {/each}
    </ul>
  {/if}

  {#if history.length}
    <h4>Завершённые</h4>
    {#each history as h (h.id)}
      <div class="done-item">
        <h3>
          {h.title} <span class="muted">· {h.sourceId}</span>
        </h3>
        {#if h.status === "error"}
          <p class="err">Ошибка: {h.error}</p>
        {:else if h.report}
          {@const r = h.report}
          <span class="chip {r.cancelled ? 'warn' : 'ok'}">{r.cancelled ? "остановлено" : "готово"}</span>
          <table>
            <tbody>
              <tr><td>Скачано глав</td><td class="num">{r.chapters_done}</td></tr>
              {#if r.chapters_skipped}
                <tr><td>Пропущено (уже были)</td><td class="num">{r.chapters_skipped}</td></tr>
              {/if}
              {#if r.chapters_locked}
                <tr><td>🔒 Платных</td><td class="num">{r.chapters_locked}</td></tr>
              {/if}
              {#if r.chapters_unreleased}
                <tr><td>⏰ Ещё не вышло</td><td class="num">{r.chapters_unreleased}</td></tr>
              {/if}
              {#if r.chapters_failed}
                <tr><td>❌ С ошибкой</td><td class="num">{r.chapters_failed}</td></tr>
              {/if}
            </tbody>
          </table>
          <p class="muted">
            Папка: <code>{joinPath(h.outputRoot, r.output_dir)}</code>
          </p>
          {#if r.errors.length}
            <details>
              <summary>Подробности ({r.errors.length})</summary>
              <ul>
                {#each r.errors as e, i (i)}<li class="muted">{e}</li>{/each}
              </ul>
            </details>
          {/if}
        {/if}
      </div>
    {/each}
  {/if}
</section>

<style>
  .downloads {
    display: flex;
    flex-direction: column;
    gap: 10px;
    max-width: 640px;
  }
  h2,
  h3,
  h4 {
    margin: 0;
  }
  .active {
    display: flex;
    flex-direction: column;
    gap: 10px;
    align-items: flex-start;
    box-shadow: var(--shadow-hard);
  }
  .msg {
    margin: 0;
    color: var(--fg-dim);
    font-size: 13px;
  }
  .bars {
    display: flex;
    flex-direction: column;
    gap: 8px;
    width: 100%;
  }
  /* Прогресс — линии скорости: движение видно даже боковым зрением */
  .bar {
    position: relative;
    height: 22px;
    border: var(--border) solid var(--rule);
    background: var(--bg-sunk);
    overflow: hidden;
  }
  .bar i {
    display: block;
    height: 100%;
    background:
      repeating-linear-gradient(115deg, rgba(255, 255, 255, 0.26) 0 6px, transparent 6px 14px),
      var(--accent);
    background-size: 40px 100%, 100% 100%;
    animation: speed 900ms linear infinite;
    transition: width 200ms ease;
  }
  @keyframes speed {
    to {
      background-position: 40px 0, 0 0;
    }
  }
  .bar span {
    position: absolute;
    inset: 0;
    display: flex;
    align-items: center;
    justify-content: center;
    font-family: var(--mono);
    font-size: 11.5px;
    font-variant-numeric: tabular-nums;
    color: #fff;
    mix-blend-mode: difference;
  }
  .rows {
    list-style: none;
    margin: 0;
    padding: 0;
    border: var(--border) solid var(--rule);
    background: var(--bg-panel);
  }
  .row {
    display: grid;
    grid-template-columns: 30px minmax(0, 1fr) auto auto auto;
    gap: 10px;
    align-items: center;
    padding: 5px 10px;
    border-bottom: 1px solid var(--rule-soft);
  }
  .row:last-child {
    border-bottom: 0;
  }
  .row .num {
    font-family: var(--mono);
    font-size: 12px;
    color: var(--fg-dim);
  }
  .qname {
    overflow: hidden;
    text-overflow: ellipsis;
    white-space: nowrap;
  }
  .src {
    font-family: var(--mono);
    font-size: 11px;
    color: var(--fg-dim);
  }
  .x {
    padding: 1px 8px;
    box-shadow: none;
    border-width: 1px;
  }
  .done-item {
    display: flex;
    flex-direction: column;
    gap: 6px;
    align-items: flex-start;
    border-top: var(--border) solid var(--rule-soft);
    padding-top: 10px;
  }
  table {
    border-collapse: collapse;
    font-size: 14px;
  }
  td {
    padding: 3px 12px 3px 0;
  }
  .num {
    text-align: right;
    font-family: var(--mono);
    font-variant-numeric: tabular-nums;
  }
  code {
    font-family: var(--mono);
    font-size: 12px;
    word-break: break-all;
  }

  @media (max-width: 700px) {
    /* Как и в главах библиотеки: пять колонок в 360px не живут. */
    .row {
      display: flex;
      gap: 8px;
      padding: 4px 8px;
    }
    .qname {
      flex: 1;
    }
    .row .src {
      display: none;
    }
  }
</style>
