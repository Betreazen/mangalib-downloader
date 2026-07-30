<script>
  // Иконки навигации: штрих currentColor, квадратные концы — та же «тушь»,
  // что и рамки кадров. SVG, а не эмодзи: эмодзи цветные и разные на
  // Windows/Android, а панель вкладок должна быть одинаковой.
  let { name, size = 22 } = $props();
</script>

<svg
  width={size}
  height={size}
  viewBox="0 0 24 24"
  fill="none"
  stroke="currentColor"
  stroke-width="2"
  stroke-linecap="square"
  stroke-linejoin="miter"
  aria-hidden="true"
>
  {#if name === "search"}
    <circle cx="10.5" cy="10.5" r="6.5" />
    <path d="M15.5 15.5 21 21" />
  {:else if name === "library"}
    <!-- корешки на полке -->
    <path d="M4 4h4v16H4zM10 4h4v16h-4zM16.5 5.5l3.5 1-3.5 13.5z" />
  {:else if name === "cabinet"}
    <!-- закладка-лента: личный раздел = «где я остановился» -->
    <path d="M6 3h12v18l-6-5-6 5z" />
  {:else if name === "top"}
    <!-- пьедестал -->
    <path d="M3 13h5v8H3zM9.5 6h5v15h-5zM16 10h5v11h-5z" />
  {:else if name === "downloads"}
    <path d="M12 3v11M7 10l5 5 5-5M4 20h16" />
  {:else if name === "settings"}
    <!-- ползунки -->
    <path d="M3 8h4M12 8h9M3 16h9M17 16h4" />
    <path d="M7 5.5h5v5H7zM12 13.5h5v5h-5z" />
  {:else if name === "more"}
    <path d="M3.5 10h3v3h-3zM10.5 10h3v3h-3zM17.5 10h3v3h-3z" />
  {:else if name === "close"}
    <path d="M5 5l14 14M19 5L5 19" />
  {/if}
</svg>

<style>
  svg {
    display: block;
    flex: none;
  }
</style>
