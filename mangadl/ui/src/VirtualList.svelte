<script>
  // Простая виртуализация длинных списков (AC-4): фиксированная высота строки,
  // рендерится только видимый срез + запас. Без зависимостей.
  let { items = [], itemHeight = 34, maxHeight = 420, row } = $props();

  let scrollTop = $state(0);
  const OVERSCAN = 8;

  const start = $derived(Math.max(0, Math.floor(scrollTop / itemHeight) - OVERSCAN));
  const visibleCount = $derived(Math.ceil(maxHeight / itemHeight) + OVERSCAN * 2);
  const end = $derived(Math.min(items.length, start + visibleCount));
  const slice = $derived(items.slice(start, end));
</script>

<div
  class="viewport"
  style:max-height="{maxHeight}px"
  onscroll={(e) => (scrollTop = e.currentTarget.scrollTop)}
>
  <div style:height="{items.length * itemHeight}px" class="spacer">
    <div style:transform="translateY({start * itemHeight}px)">
      {#each slice as item, i (start + i)}
        <div class="row" style:height="{itemHeight}px">
          {@render row(item, start + i)}
        </div>
      {/each}
    </div>
  </div>
</div>

<style>
  .viewport {
    overflow-y: auto;
    border: 1px solid #2b2d36;
    border-radius: 6px;
  }
  .spacer {
    position: relative;
  }
  .row {
    display: flex;
    align-items: center;
    box-sizing: border-box;
    padding: 0 8px;
    border-bottom: 1px solid #22242c;
  }
</style>
