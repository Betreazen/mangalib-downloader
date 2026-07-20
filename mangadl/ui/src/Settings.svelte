<script>
  // Экран «Настройки/токены» (ARCHITECTURE §9.4): папка назначения, опции
  // скачки, токены источников. Окно захвата токена из вебвью — Фаза 6;
  // пока токен можно вставить вручную (тот же tokens.json, что у Python).
  import { invoke } from "@tauri-apps/api/core";

  let { settings, sources = [] } = $props();

  let tokenIds = $state([]);
  let tokenSource = $state("");
  let tokenValue = $state("");
  let notice = $state("");

  async function refreshTokens() {
    try {
      tokenIds = await invoke("list_tokens");
    } catch (e) {
      notice = String(e);
    }
  }
  refreshTokens();

  async function pickDir() {
    const dir = await invoke("pick_output_dir");
    if (dir) settings.outputRoot = dir;
  }

  async function saveToken() {
    if (!tokenSource || !tokenValue.trim()) return;
    notice = "";
    try {
      await invoke("save_token", { sourceId: tokenSource, token: tokenValue.trim() });
      tokenValue = "";
      notice = `Токен для ${tokenSource} сохранён.`;
      await refreshTokens();
    } catch (e) {
      notice = String(e);
    }
  }

  async function removeToken(id) {
    notice = "";
    try {
      await invoke("clear_token", { sourceId: id });
      await refreshTokens();
    } catch (e) {
      notice = String(e);
    }
  }
</script>

<section class="settings">
  <h3>Скачивание</h3>
  <label class="dir">
    Папка назначения
    <span class="row">
      <input bind:value={settings.outputRoot} />
      <button onclick={pickDir}>📁 Выбрать…</button>
    </span>
  </label>
  <label class="row"
    ><input type="checkbox" bind:checked={settings.makeCbz} /> собирать CBZ</label
  >
  <label class="row"
    ><input type="checkbox" bind:checked={settings.convert} /> конвертировать в JPEG
    (папка converted)</label
  >
  <label class="row"
    ><input type="checkbox" bind:checked={settings.skipExisting} /> пропускать уже
    скачанные главы (докачка)</label
  >

  <h3>Токены источников</h3>
  <p class="muted">
    Для 18+/лицензированных тайтлов (*Lib). Захват из окна логина появится в
    Фазе 6 — пока можно вставить Bearer-токен вручную.
  </p>
  {#if tokenIds.length}
    <ul>
      {#each tokenIds as id (id)}
        <li>
          🔑 {id}
          <button class="small" onclick={() => removeToken(id)}>удалить</button>
        </li>
      {/each}
    </ul>
  {:else}
    <p class="muted">Сохранённых токенов нет.</p>
  {/if}
  <div class="row token-form">
    <select bind:value={tokenSource}>
      <option value="" disabled>источник…</option>
      {#each sources.filter((s) => s.status !== "stub") as s (s.id)}
        <option value={s.id}>{s.id}</option>
      {/each}
    </select>
    <input bind:value={tokenValue} placeholder="Bearer-токен (eyJ…)" />
    <button disabled={!tokenSource || !tokenValue.trim()} onclick={saveToken}>
      Сохранить
    </button>
  </div>
  {#if notice}<p class="muted">{notice}</p>{/if}
</section>

<style>
  .settings {
    display: flex;
    flex-direction: column;
    gap: 10px;
    max-width: 640px;
  }
  h3 {
    margin: 8px 0 0;
  }
  label {
    display: flex;
    flex-direction: column;
    gap: 4px;
  }
  .row {
    flex-direction: row;
    display: flex;
    align-items: center;
    gap: 8px;
    flex-wrap: wrap;
  }
  .dir input {
    flex: 1;
    min-width: 200px;
  }
  ul {
    margin: 0;
    padding-left: 8px;
    list-style: none;
  }
  li {
    display: flex;
    align-items: center;
    gap: 8px;
    padding: 2px 0;
  }
  .token-form input {
    flex: 1;
    min-width: 180px;
  }
  .small {
    padding: 2px 8px;
    font-size: 12px;
  }
  .muted {
    color: #9aa0ab;
  }
</style>
