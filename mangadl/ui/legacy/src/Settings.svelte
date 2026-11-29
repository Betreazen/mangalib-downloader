<script>
  // Экран «Настройки»: папка назначения, опции скачки и
  // аккаунты сайтов. Захват токена из окна логина (dev): «Войти»
  // открывает вебвью источника, скрипт ловит JWT/cookie/сессию и кладёт в
  // tokens.json. Ручная вставка токена — запасной путь (под спойлером).
  import { invoke } from "@tauri-apps/api/core";
  import { listen } from "@tauri-apps/api/event";
  import { onMount } from "svelte";

  let { settings, sources = [], devtools = false, desktop = true } = $props();

  let tokenIds = $state([]);
  let tokenSource = $state("");
  let tokenValue = $state("");
  let notice = $state("");
  let loginSources = $state([]);
  let showManual = $state(false);

  // Аккаунты сайтов: все источники с окном логина + отметка «захвачено».
  let accounts = $derived(
    loginSources.map((id) => ({
      id,
      name: sources.find((s) => s.id === id)?.name ?? id,
      captured: tokenIds.includes(id),
    })),
  );
  let capturedCount = $derived(accounts.filter((a) => a.captured).length);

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
    // Токен пойман в окне логина -> обновить отметки.
    const un = listen("token://captured", async (e) => {
      notice = `🔑 ${e.payload}: вход сохранён.`;
      await refreshTokens();
    });
    return () => un.then((f) => f());
  });

  async function openLogin(id) {
    notice = "";
    try {
      await invoke("open_login", { sourceId: id });
      notice = `Открыто окно входа «${id}». Войди в аккаунт — токен поймается сам.`;
    } catch (e) {
      notice = String(e);
    }
  }

  async function pickDir() {
    try {
      const dir = await invoke("pick_output_dir");
      if (dir) settings.outputRoot = dir;
    } catch (e) {
      notice = String(e);
    }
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

  // Перенос логинов между устройствами строкой: файловый экспорт на Android
  // недоступен (диалог отдаёт SAF-URI без пути ФС), а строку можно передать
  // себе любым способом и вставить в поле.
  let showTransfer = $state(false);
  let transferOut = $state("");
  let transferIn = $state("");

  async function makeTransfer() {
    notice = "";
    try {
      transferOut = await invoke("tokens_export_blob");
    } catch (e) {
      notice = String(e);
    }
  }

  async function applyTransfer() {
    if (!transferIn.trim()) return;
    notice = "";
    try {
      const n = await invoke("tokens_import_blob", { blob: transferIn });
      transferIn = "";
      notice = `Перенесено логинов: ${n}.`;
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
  <!-- Папка назначения — только на ПК. На Android произвольную папку выбрать
       нельзя (SAF отдаёт content://, а не путь ФС), поэтому вместо поля с
       кнопкой, которые ничего не меняют, — одна строка о том, куда пишем. -->
  {#if desktop}
    <label class="dir">
      Папка назначения
      <span class="row">
        <input bind:value={settings.outputRoot} />
        <button onclick={pickDir}>📁 Выбрать…</button>
      </span>
    </label>
  {:else}
    <p class="muted">
      Скачивается во внутреннюю папку приложения — на этом устройстве её сменить
      нельзя.
    </p>
  {/if}
  <label class="row">
    <input type="checkbox" bind:checked={settings.makeCbz} /> дополнительно собирать
    CBZ-файлы глав (для внешних читалок)
  </label>
  <label class="row">
    <input type="checkbox" bind:checked={settings.skipExisting} /> пропускать уже
    скачанные главы (докачка)
  </label>
  <label class="row">
    проверять новые главы отслеживаемых тайтлов каждые
    <input class="hours" type="number" min="1" max="48" bind:value={settings.trackerHours} />
    ч (при запуске — всегда)
  </label>

  <h3>Вид</h3>
  <div class="row">
    <button class:primary={settings.theme !== "light"} onclick={() => (settings.theme = "dark")}>
      ◐ Тушь (тёмная)
    </button>
    <button class:primary={settings.theme === "light"} onclick={() => (settings.theme = "light")}>
      ◑ Бумага (светлая)
    </button>
  </div>

  {#if devtools && accounts.length}
    <div class="acc-head">
      <h3>Аккаунты сайтов</h3>
      <span class="counter">{capturedCount} / {accounts.length}</span>
    </div>
    <p class="muted">
      «Войти» открывает окно входа сайта — токен/сессия ловятся сами. Галочка —
      вход сохранён.
    </p>

    <div class="acc-grid">
      {#each accounts as a (a.id)}
        <div class="acc" class:on={a.captured}>
          <span class="mark" aria-hidden="true">{a.captured ? "✓" : "○"}</span>
          <span class="acc-name" title={a.id}>{a.name}</span>
          <span class="acc-actions">
            {#if a.captured}
              <button class="ghost" title="Войти заново / обновить токен" onclick={() => openLogin(a.id)}>↻</button>
              <button class="ghost danger" title="Удалить сохранённый вход" onclick={() => removeToken(a.id)}>✕</button>
            {:else}
              <button class="enter" onclick={() => openLogin(a.id)}>Войти</button>
            {/if}
          </span>
        </div>
      {/each}
    </div>
  {/if}

  <button class="disclosure" onclick={() => (showTransfer = !showTransfer)}>
    {showTransfer ? "▾" : "▸"} Перенести логины на другое устройство
  </button>
  {#if showTransfer}
    <div class="transfer">
      <p class="muted">
        Строка ниже содержит ваши входы на сайты — она равносильна доступу к
        аккаунтам. Передавайте её только себе и удаляйте из переписки после
        переноса.
      </p>
      <div class="row">
        <button onclick={makeTransfer}>Получить строку с этого устройства</button>
      </div>
      {#if transferOut}
        <textarea readonly rows="3" value={transferOut}></textarea>
      {/if}
      <label>
        Вставить строку с другого устройства
        <textarea bind:value={transferIn} rows="3" placeholder="MDLKEYS1:…"></textarea>
      </label>
      <div class="row">
        <button class="primary" disabled={!transferIn.trim()} onclick={applyTransfer}>
          Перенести логины
        </button>
      </div>
    </div>
  {/if}

  <button class="disclosure" onclick={() => (showManual = !showManual)}>
    {showManual ? "▾" : "▸"} Ручной ввод токена (Bearer / Cookie)
  </button>
  {#if showManual}
    <div class="row token-form">
      <select bind:value={tokenSource}>
        <option value="" disabled>источник…</option>
        {#each sources.filter((s) => s.status !== "stub") as s (s.id)}
          <option value={s.id}>{s.id}</option>
        {/each}
      </select>
      <input bind:value={tokenValue} placeholder="Bearer eyJ… или Cookie: name=val" />
      <button disabled={!tokenSource || !tokenValue.trim()} onclick={saveToken}>
        Сохранить
      </button>
    </div>
  {/if}

  {#if notice}<p class="notice">{notice}</p>{/if}
</section>

<style>
  .settings {
    display: flex;
    flex-direction: column;
    gap: 10px;
    max-width: 720px;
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
  .hours {
    width: 64px;
  }

  /* Аккаунты */
  .acc-head {
    display: flex;
    align-items: baseline;
    gap: 10px;
    margin-top: 6px;
  }
  .counter {
    font-family: var(--mono);
    font-size: 12px;
    color: var(--ok);
    border: 1.5px solid var(--ok);
    padding: 0 8px;
  }
  .acc-grid {
    display: grid;
    grid-template-columns: repeat(auto-fill, minmax(210px, 1fr));
    gap: var(--gutter);
  }
  .acc {
    display: flex;
    align-items: center;
    gap: 9px;
    padding: 7px 10px;
    border: var(--border) solid var(--rule);
    background: var(--bg-panel);
    transition: background 0.15s;
  }
  .acc.on {
    border-color: var(--ok);
  }
  .mark {
    flex: none;
    width: 20px;
    height: 20px;
    display: grid;
    place-items: center;
    font-family: var(--mono);
    font-size: 12px;
    font-weight: 700;
    color: var(--fg-dim);
    border: 1px solid var(--rule-soft);
  }
  .acc.on .mark {
    color: var(--bg);
    background: var(--ok);
    border-color: var(--ok);
  }
  .acc-name {
    flex: 1;
    min-width: 0;
    overflow: hidden;
    text-overflow: ellipsis;
    white-space: nowrap;
    font-size: 13px;
  }
  .acc-actions {
    flex: none;
    display: flex;
    gap: 4px;
  }
  .enter {
    padding: 3px 12px;
    font-size: 11px;
    background: var(--accent);
    color: var(--accent-fg);
    box-shadow: none;
  }
  .ghost {
    width: 26px;
    height: 26px;
    padding: 0;
    font-size: 12px;
    line-height: 1;
    background: transparent;
    border: 1px solid var(--rule-soft);
    color: var(--fg-dim);
    box-shadow: none;
  }
  /* Только у настоящей мыши: на таче :hover «залипает» после тапа. */
  @media (hover: hover) {
    .ghost:hover:not(:disabled) {
      border-color: var(--rule);
      color: var(--fg);
      transform: none;
      box-shadow: none;
    }
    .ghost.danger:hover:not(:disabled) {
      border-color: var(--crit);
      color: var(--crit);
    }
  }

  /* Ручной ввод */
  .disclosure {
    align-self: flex-start;
    margin-top: 6px;
    padding: 4px 0;
    background: none;
    border: none;
    box-shadow: none;
    color: var(--fg-dim);
    font-size: 11px;
  }
  @media (hover: hover) {
    .disclosure:hover:not(:disabled) {
      background: none;
      color: var(--fg);
      transform: none;
      box-shadow: none;
    }
  }
  .token-form input {
    flex: 1;
    min-width: 180px;
  }

  /* Перенос логинов */
  .transfer {
    display: flex;
    flex-direction: column;
    gap: 8px;
    border: var(--border) solid var(--rule);
    background: var(--bg-panel);
    padding: 10px;
  }
  .transfer textarea {
    font-family: var(--mono);
    font-size: 12px;
    background: var(--bg-sunk);
    color: var(--fg);
    border: var(--border) solid var(--rule);
    border-radius: 0;
    padding: 7px 9px;
    width: 100%;
    box-sizing: border-box;
    resize: vertical;
    word-break: break-all;
  }

  .muted {
    margin: 2px 0;
    font-size: 13px;
  }
</style>
