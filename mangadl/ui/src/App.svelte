<script>
  // Корень приложения. Основной UI загрузчика — Фаза 4; сейчас (Фаза 5) —
  // QA-панель per-site тестирования (TESTING §1). Включение панели:
  //  - режим запуска: MANGADL_MODE=site-test или `--mode site-test`;
  //  - хоткей Ctrl+Shift+D (только в сборке с фичей devtools).
  import { invoke } from "@tauri-apps/api/core";
  import QaPanel from "./QaPanel.svelte";

  let bootstrap = $state(null);
  let showQa = $state(false);

  invoke("app_bootstrap").then((b) => {
    bootstrap = b;
    showQa = b.devtools && b.mode === "site-test";
  });

  function onKeydown(e) {
    if (bootstrap?.devtools && e.ctrlKey && e.shiftKey && e.code === "KeyD") {
      e.preventDefault();
      showQa = !showQa;
    }
  }
</script>

<svelte:window onkeydown={onKeydown} />

{#if bootstrap === null}
  <p class="muted">Загрузка…</p>
{:else if showQa}
  <QaPanel sources={bootstrap.sources} onclose={() => (showQa = false)} />
{:else}
  <main class="placeholder">
    <h1>MangaDL</h1>
    <p class="muted">Основной интерфейс загрузчика появится в Фазе 4.</p>
    {#if bootstrap.devtools}
      <p class="muted">
        🧪 QA-панель: <kbd>Ctrl</kbd>+<kbd>Shift</kbd>+<kbd>D</kbd> или запуск с
        <code>MANGADL_MODE=site-test</code>.
      </p>
      <button onclick={() => (showQa = true)}>🧪 Открыть QA-панель</button>
    {/if}
  </main>
{/if}

<style>
  :global(body) {
    margin: 0;
    font-family: "Segoe UI", system-ui, sans-serif;
    background: #14151a;
    color: #e6e6e6;
  }
  :global(button) {
    background: #2b2d36;
    color: #e6e6e6;
    border: 1px solid #3d404d;
    border-radius: 6px;
    padding: 6px 14px;
    cursor: pointer;
  }
  :global(button:hover:not(:disabled)) {
    background: #363945;
  }
  :global(button:disabled) {
    opacity: 0.5;
    cursor: default;
  }
  .placeholder {
    max-width: 640px;
    margin: 15vh auto;
    text-align: center;
  }
  .muted {
    color: #9aa0ab;
  }
</style>
