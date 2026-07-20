<script>
  // Per-site QA-панель (TESTING §1): switcher источника, точечные шаги
  // pipeline, тайминги, превью первой страницы, «Save as fixture», вкладка
  // «Здоровье источников» (doctor, TESTING §2).
  import { invoke } from "@tauri-apps/api/core";

  let { sources = [], onclose } = $props();

  let tab = $state("test"); // test | doctor
  let sourceId = $state(sources[0]?.id ?? "");
  let query = $state("берсерк");
  let useToken = $state(false);
  let busy = $state(false);
  let report = $state(null);
  let recordSaved = $state(null);
  let doctorRows = $state(null);
  let error = $state("");

  const meta = $derived(sources.find((s) => s.id === sourceId));

  async function run(stopAfter) {
    busy = true;
    error = "";
    recordSaved = null;
    try {
      report = await invoke("dev_run_site_test", {
        sourceId,
        query,
        useToken,
        opts: { stop_after: stopAfter, preview: stopAfter === "download" },
      });
    } catch (e) {
      error = String(e);
    } finally {
      busy = false;
    }
  }

  async function saveFixture() {
    busy = true;
    error = "";
    try {
      const res = await invoke("dev_record", { sourceId, query, useToken });
      report = res.report;
      recordSaved = res.saved;
      if (res.error) error = res.error;
    } catch (e) {
      error = String(e);
    } finally {
      busy = false;
    }
  }

  async function runDoctor() {
    busy = true;
    error = "";
    doctorRows = null;
    try {
      doctorRows = await invoke("dev_doctor");
    } catch (e) {
      error = String(e);
    } finally {
      busy = false;
    }
  }
</script>

<main class="panel">
  <header>
    <h2>🧪 QA: тест источников</h2>
    <nav>
      <button class:active={tab === "test"} onclick={() => (tab = "test")}>Per-site тест</button>
      <button class:active={tab === "doctor"} onclick={() => (tab = "doctor")}>Здоровье источников</button>
      {#if onclose}<button onclick={onclose}>✕ Закрыть</button>{/if}
    </nav>
  </header>

  {#if tab === "test"}
    <section class="controls">
      <label>
        Источник
        <select bind:value={sourceId}>
          {#each sources as s (s.id)}
            <option value={s.id}>{s.id} — {s.status}{s.can_download ? "" : " (meta-only)"}</option>
          {/each}
        </select>
      </label>
      <label>
        Запрос
        <input bind:value={query} placeholder="название тайтла" />
      </label>
      <label class="row">
        <input type="checkbox" bind:checked={useToken} />
        с токеном (tokens.json)
      </label>
      {#if meta?.notes}<p class="muted">ℹ {meta.notes}</p>{/if}
      <div class="row">
        <button disabled={busy} onclick={() => run("download")}>▶ Run full pipeline</button>
        <button disabled={busy} onclick={() => run("search")}>Search only</button>
        <button disabled={busy} onclick={() => run("chapters")}>Chapters only</button>
        <button disabled={busy} onclick={() => run("pages")}>Pages only</button>
        <button disabled={busy} onclick={saveFixture}>💾 Save as fixture</button>
      </div>
    </section>

    {#if busy}<p class="muted">Выполняю…</p>{/if}
    {#if error}<p class="err">{error}</p>{/if}

    {#if report}
      <section class="report">
        <h3>
          {report.source_id}:
          {#if report.error}<span class="err">FAIL</span>{:else}<span class="ok">OK</span>{/if}
        </h3>
        <table>
          <thead><tr><th>шаг</th><th>мс</th><th>итог</th><th>детали</th></tr></thead>
          <tbody>
            {#each report.steps as s (s.name)}
              <tr>
                <td>{s.name}</td>
                <td class="num">{s.ms}</td>
                <td>{s.ok ? "✅" : "❌"}</td>
                <td>{s.detail}</td>
              </tr>
            {/each}
          </tbody>
        </table>
        <p>
          Тайтлов: <b>{report.titles_found}</b> · глав: <b>{report.chapters_found}</b> ·
          страниц: <b>{report.pages_found}</b>
          {#if report.detected_format}· формат: <b>{report.detected_format}</b>{/if}
        </p>
        {#if report.error}<p class="err">Ошибка: {report.error}</p>{/if}
        {#if report.branches.length}
          <p>Ветки перевода: {report.branches.join(" · ")}</p>
        {/if}
        {#if report.sample_page_urls.length}
          <details>
            <summary>URL первых страниц ({report.sample_page_urls.length})</summary>
            <ul>
              {#each report.sample_page_urls as u (u)}<li class="url">{u}</li>{/each}
            </ul>
          </details>
        {/if}
        {#if report.first_page_preview_b64}
          <figure>
            <img src={"data:image/png;base64," + report.first_page_preview_b64} alt="превью первой страницы" />
            <figcaption class="muted">Превью первой скачанной страницы</figcaption>
          </figure>
        {/if}
        {#if recordSaved}
          <details open>
            <summary>Записанные фикстуры ({recordSaved.length})</summary>
            <ul>
              {#each recordSaved as p (p)}<li class="url">{p}</li>{/each}
            </ul>
          </details>
        {/if}
      </section>
    {/if}
  {:else}
    <section class="controls">
      <button disabled={busy} onclick={runDoctor}>🩺 Перепроверить все источники</button>
    </section>
    {#if busy}<p class="muted">Опрашиваю сайты…</p>{/if}
    {#if error}<p class="err">{error}</p>{/if}
    {#if doctorRows}
      <table>
        <thead><tr><th>id</th><th>статус</th><th>мс</th><th>результат</th></tr></thead>
        <tbody>
          {#each doctorRows as r (r.id)}
            <tr>
              <td>{r.id}</td>
              <td>{r.status}</td>
              <td class="num">{r.skipped ? "—" : r.ms}</td>
              <td>
                {#if r.skipped}⏭ {r.message}
                {:else if r.ok}✅ {r.message}
                {:else if r.verified_failure}❌ FAIL: {r.message}
                {:else}⚠️ warn: {r.message}{/if}
              </td>
            </tr>
          {/each}
        </tbody>
      </table>
    {/if}
  {/if}
</main>

<style>
  .panel {
    max-width: 900px;
    margin: 0 auto;
    padding: 16px;
  }
  header {
    display: flex;
    justify-content: space-between;
    align-items: center;
    flex-wrap: wrap;
    gap: 8px;
  }
  nav {
    display: flex;
    gap: 8px;
  }
  button.active {
    border-color: #7aa2f7;
  }
  .controls {
    display: flex;
    flex-direction: column;
    gap: 8px;
    margin: 12px 0;
  }
  label {
    display: flex;
    flex-direction: column;
    gap: 4px;
    max-width: 420px;
  }
  .row {
    flex-direction: row;
    align-items: center;
    gap: 8px;
    flex-wrap: wrap;
    max-width: none;
  }
  select,
  input {
    background: #1e2028;
    color: #e6e6e6;
    border: 1px solid #3d404d;
    border-radius: 6px;
    padding: 6px 8px;
  }
  table {
    border-collapse: collapse;
    width: 100%;
  }
  th,
  td {
    border-bottom: 1px solid #2b2d36;
    padding: 4px 8px;
    text-align: left;
  }
  .num {
    text-align: right;
    font-variant-numeric: tabular-nums;
  }
  .ok {
    color: #9ece6a;
  }
  .err {
    color: #f7768e;
  }
  .muted {
    color: #9aa0ab;
  }
  .url {
    font-family: monospace;
    font-size: 12px;
    word-break: break-all;
  }
  img {
    max-width: 240px;
    border: 1px solid #3d404d;
    border-radius: 6px;
  }
</style>
