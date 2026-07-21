<script>
  // Экран «Загрузки» (Ф5): активная задача с прогрессом + очередь ожидающих
  // (удаляемых) + история сессии с отчётами. Очередью владеет App.svelte.
  import { invoke } from "@tauri-apps/api/core";

  let { job, queue = [], history = [], onremove } = $props();

  const pct = (done, total) => (total ? Math.round((100 * done) / total) : 0);
</script>

<section class="downloads">
  {#if !job && !queue.length && !history.length}
    <p class="muted">Загрузок пока не было. Найдите тайтл и выберите главы.</p>
  {/if}

  {#if job}
    <h3>
      {job.title} <span class="muted">· {job.sourceId}</span>
    </h3>
    {@const p = job.progress}
    <p>{p?.message ?? "Начинаю…"}</p>
    <div class="bars">
      <label>
        Главы: {p?.chapters_done ?? 0}/{p?.chapters_total ?? "?"}
        <progress value={p?.chapters_done ?? 0} max={p?.chapters_total ?? 1}></progress>
      </label>
      <label>
        Страницы: {p?.pages_done ?? 0}/{p?.pages_total ?? "?"}
        ({pct(p?.pages_done ?? 0, p?.pages_total ?? 0)}%)
        <progress value={p?.pages_done ?? 0} max={p?.pages_total || 1}></progress>
      </label>
    </div>
    <!-- Отмена активной не рвёт очередь — следующая стартует сама (AC Ф5). -->
    <button onclick={() => invoke("cancel_download")}>✖ Отменить текущую</button>
  {/if}

  {#if queue.length}
    <h4>В очереди ({queue.length})</h4>
    <ul class="list">
      {#each queue as t (t.id)}
        <li>
          <span class="qname">{t.title}</span>
          <span class="muted">· {t.sourceId} · {t.chapters.length} гл.</span>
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
          <h4>{r.cancelled ? "⏹ Остановлено" : "✅ Готово"}</h4>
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
            Папка: <code>{h.outputRoot}\{r.output_dir.replaceAll("/", "\\")}</code>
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
  h3,
  h4 {
    margin: 0;
  }
  .bars {
    display: flex;
    flex-direction: column;
    gap: 8px;
  }
  .bars label {
    display: flex;
    flex-direction: column;
    gap: 4px;
  }
  progress {
    width: 100%;
    height: 10px;
    accent-color: #7aa2f7;
  }
  button {
    align-self: start;
  }
  .list {
    list-style: none;
    margin: 0;
    padding: 0;
    display: flex;
    flex-direction: column;
    gap: 4px;
  }
  .list li {
    display: flex;
    align-items: center;
    gap: 8px;
    background: #1e2028;
    border-radius: 6px;
    padding: 6px 10px;
  }
  .qname {
    overflow: hidden;
    text-overflow: ellipsis;
    white-space: nowrap;
  }
  .x {
    margin-left: auto;
    padding: 2px 8px;
  }
  .done-item {
    display: flex;
    flex-direction: column;
    gap: 6px;
    border-top: 1px solid #2b2d36;
    padding-top: 10px;
  }
  table {
    border-collapse: collapse;
  }
  td {
    padding: 3px 10px 3px 0;
  }
  .num {
    text-align: right;
    font-variant-numeric: tabular-nums;
  }
  code {
    font-size: 12px;
    word-break: break-all;
  }
  .err {
    color: #f7768e;
  }
  .muted {
    color: #9aa0ab;
  }
</style>
