<script>
  // Экран «Загрузки» (ARCHITECTURE §9.3): прогресс по событиям
  // `download://progress`, отмена, итоговый отчёт.
  import { invoke } from "@tauri-apps/api/core";

  let { job } = $props();

  const pct = (done, total) => (total ? Math.round((100 * done) / total) : 0);
</script>

<section class="downloads">
  {#if !job}
    <p class="muted">Загрузок пока не было. Найдите тайтл и выберите главы.</p>
  {:else}
    <h3>
      {job.title} <span class="muted">· {job.sourceId}</span>
    </h3>

    {#if job.status === "running"}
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
      <button onclick={() => invoke("cancel_download")}>✖ Отменить</button>
    {:else if job.status === "error"}
      <p class="err">Ошибка: {job.error}</p>
    {:else if job.report}
      {@const r = job.report}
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
      <p class="muted">Папка: <code>{job.outputRoot}\{r.output_dir.replaceAll("/", "\\")}</code></p>
      {#if r.errors.length}
        <details>
          <summary>Подробности ({r.errors.length})</summary>
          <ul>
            {#each r.errors as e, i (i)}<li class="muted">{e}</li>{/each}
          </ul>
        </details>
      {/if}
    {/if}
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
