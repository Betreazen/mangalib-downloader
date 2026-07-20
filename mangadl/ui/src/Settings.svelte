<script>
  // Экран «Настройки/токены» (ARCHITECTURE §9.4): папка назначения, опции
  // скачки, токены источников. Захват токена из окна логина (Фаза 6, dev):
  // «войти и поймать» открывает вебвью источника, скрипт ловит Bearer из
  // localStorage и кладёт в tokens.json (тот же файл, что у Python). Ручная
  // вставка Bearer остаётся как запасной путь.
  import { invoke } from "@tauri-apps/api/core";
  import { listen } from "@tauri-apps/api/event";
  import { onMount } from "svelte";

  let { settings, sources = [], devtools = false } = $props();

  let tokenIds = $state([]);
  let tokenSource = $state("");
  let tokenValue = $state("");
  let notice = $state("");
  let loginSources = $state([]);

  async function refreshTokens() {
    try {
      tokenIds = await invoke("list_tokens");
    } catch (e) {
      notice = String(e);
    }
  }
  refreshTokens();

  onMount(() => {
    if (devtools) {
      invoke("login_sources")
        .then((ids) => (loginSources = ids))
        .catch(() => {});
    }
    // Токен пойман в окне логина -> обновить список сохранённых.
    const un = listen("token://captured", async (e) => {
      notice = `🔑 Токен для ${e.payload} пойман и сохранён.`;
      await refreshTokens();
    });
    return () => un.then((f) => f());
  });

  async function openLogin(id) {
    notice = "";
    try {
      await invoke("open_login", { sourceId: id });
      notice = `Открыто окно логина ${id}. Войди в аккаунт — токен поймается сам.`;
    } catch (e) {
      notice = String(e);
    }
  }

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
    Для 18+/лицензированных тайтлов (*Lib). {#if devtools}Нажми «войти и поймать»
    — откроется окно логина сайта, токен подхватится сам после входа.{/if}
    Bearer-токен можно вставить и вручную.
  </p>

  {#if devtools && loginSources.length}
    <div class="row login-btns">
      {#each loginSources as id (id)}
        <button class="small" onclick={() => openLogin(id)}>🔓 войти: {id}</button>
      {/each}
    </div>
  {/if}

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
  .login-btns {
    gap: 6px;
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
