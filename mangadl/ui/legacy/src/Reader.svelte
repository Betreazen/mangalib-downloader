<script>
  // Читалка (Ф2): полноэкранный оверлей. Постранично (клик по краям /
  // стрелки / свайп) или вертикальный скролл (вебтуны, автодетект + ручной
  // тумблер). RTL, зеркало, предзагрузка ±2, прогресс с дебаунсом ~1с,
  // автопереход в следующую главу + пометка read, закладка текущей страницы.
  import { invoke, convertFileSrc } from "@tauri-apps/api/core";
  import { backCloses } from "./back.js";

  let {
    outputRoot,
    titleDir,
    chapters,
    startIndex = 0,
    startPage = 0,
    state: initialState,
    onpatch,
    onclose,
  } = $props();

  // svelte-ignore state_referenced_locally -- стартовые значения и нужны:
  // Library пересоздаёт Reader при каждом открытии.
  let index = $state(startIndex);
  // svelte-ignore state_referenced_locally
  let page = $state(startPage);
  // svelte-ignore state_referenced_locally
  let st = $state(initialState); // локальная копия TitleState
  let pages = $state([]); // url'ы страниц текущей главы (convertFileSrc)
  let webtoon = $state(false);
  let busy = $state(true);
  let error = $state("");
  let pendingLastPage = false; // листание назад через границу главы
  let readMarked = false; // страховка от повторных read-патчей в скролле
  let jumpToPage = null; // восстановление позиции в скролл-режиме
  let scrollBox = $state(null);

  const chapter = $derived(chapters[index]);
  const rtl = $derived(st.reader?.rtl ?? false);
  const mirror = $derived(st.reader?.mirror ?? false);
  // Режим: ручной выбор запоминается в state.reader.mode, иначе автодетект.
  const mode = $derived(st.reader?.mode || (webtoon ? "scroll" : "pages"));
  const bmKey = $derived(`${chapter.key}:${page}`);
  const bookmarked = $derived(!!st.bookmarks?.[bmKey]);

  const now = () => Math.floor(Date.now() / 1000);

  // Android: системная «Назад» закрывает читалку, а не приложение.
  $effect(() => backCloses(onclose));

  async function patch(p) {
    try {
      st = await invoke("state_patch", { outputRoot, dir: titleDir, patch: p });
      onpatch?.(st);
    } catch (e) {
      error = String(e);
    }
  }

  async function loadChapter() {
    // Быстрое листание: поздний ответ по старой главе не должен затереть
    // страницы уже показанной новой (заголовок и картинки разъедутся).
    const dir = chapter.dir;
    busy = true;
    error = "";
    readMarked = false;
    try {
      const r = await invoke("reader_pages", {
        outputRoot,
        dir: titleDir,
        chapterDir: dir,
      });
      if (dir !== chapter.dir) return;
      // Не .map(convertFileSrc): map передаёт индекс вторым аргументом,
      // а это параметр protocol → получались url вида http://0.localhost/.
      pages = r.pages.map((p) => convertFileSrc(p));
      webtoon = r.webtoon;
      if (pendingLastPage) {
        page = Math.max(0, pages.length - 1);
        pendingLastPage = false;
      }
      if (page >= pages.length) page = 0;
      jumpToPage = page;
      saveProgress();
    } catch (e) {
      if (dir !== chapter.dir) return;
      error = String(e);
      pages = [];
    }
    busy = false;
  }
  $effect(() => {
    index;
    loadChapter();
  });

  // Позиция пишется на каждом перелистывании, но с дебаунсом ~1с (unix-секунды
  // в updated_at — без дебаунса потерялись бы промежуточные записи).
  let progressTimer;
  function saveProgress() {
    clearTimeout(progressTimer);
    progressTimer = setTimeout(() => {
      patch({ progress: { chapter: chapter.key, page, updated_at: now() } });
    }, 1000);
  }
  // При закрытии — финальная запись позиции без дебаунса.
  $effect(() => {
    return () => {
      clearTimeout(progressTimer);
      invoke("state_patch", {
        outputRoot,
        dir: titleDir,
        patch: { progress: { chapter: chapters[index].key, page, updated_at: now() } },
      })
        .then((s) => onpatch?.(s))
        .catch(() => {});
    };
  });

  // Предзагрузка ±2 страниц (страничный режим; в скролле — native lazy).
  $effect(() => {
    if (mode !== "pages") return;
    for (const off of [1, 2, -1, -2]) {
      const src = pages[page + off];
      if (src) new Image().src = src;
    }
  });

  // Восстановление позиции в скролл-режиме (после отрисовки картинок).
  // ponytail: прыжок приблизительный — lazy-картинки выше ещё без высоты.
  $effect(() => {
    if (mode === "scroll" && !busy && scrollBox && jumpToPage) {
      const img = scrollBox.querySelectorAll("img")[jumpToPage];
      if (img) scrollBox.scrollTop = img.offsetTop;
      jumpToPage = null;
    }
  });

  // ---- навигация (delta: +1 вперёд, -1 назад; RTL инвертирует только ввод) ----
  function go(delta) {
    if (mode === "scroll") return;
    const target = page + delta;
    if (target < 0) {
      if (index > 0) {
        pendingLastPage = true;
        page = 0;
        index -= 1;
      }
      return;
    }
    if (target >= pages.length) {
      finishChapter();
      return;
    }
    page = target;
    saveProgress();
  }

  // Конец главы: пометить read + автопереход к следующей (последняя — закрыть).
  function finishChapter() {
    patch({ read: { [chapter.key]: { updated_at: now() } } });
    if (index + 1 < chapters.length) {
      page = 0;
      index += 1;
    } else {
      onclose();
    }
  }

  // Три зоны: края листают, середина показывает/прячет панель. На тач-экране
  // это единственный способ вернуть панель — mousemove там не приходит.
  function zoneAt(x, w) {
    if (x < w / 3) go(rtl ? 1 : -1);
    else if (x > (2 * w) / 3) go(rtl ? -1 : 1);
    else toggleChrome();
  }

  function clickAt(e) {
    zoneAt(e.clientX, e.currentTarget.clientWidth);
  }

  function onKeydown(e) {
    if (e.key === "Escape") {
      e.preventDefault();
      onclose();
      return;
    }
    if (mode === "scroll") return; // скроллом управляет сам контейнер
    if (e.key === "ArrowRight") go(rtl ? -1 : 1);
    else if (e.key === "ArrowLeft") go(rtl ? 1 : -1);
    else if (e.key === " ") {
      e.preventDefault();
      go(1);
    }
  }

  let touchX = null;
  function touchStart(e) {
    touchX = e.touches[0].clientX;
  }
  function touchEnd(e) {
    if (touchX === null) return;
    const dx = e.changedTouches[0].clientX - touchX;
    touchX = null;
    if (Math.abs(dx) < 50) return; // не свайп — зоны разберёт click
    const forward = dx < 0 ? 1 : -1; // свайп влево = вперёд
    go(rtl ? -forward : forward);
  }

  // ---- скролл-режим: текущая страница + read у дна ----
  function onScroll(e) {
    const box = e.currentTarget;
    const imgs = box.querySelectorAll("img");
    let i = 0;
    for (; i < imgs.length; i++) {
      if (imgs[i].offsetTop + imgs[i].offsetHeight / 2 > box.scrollTop) break;
    }
    if (i < pages.length && i !== page) {
      page = i;
      saveProgress();
    }
    if (!readMarked && box.scrollTop + box.clientHeight >= box.scrollHeight - 4) {
      readMarked = true;
      patch({ read: { [chapter.key]: { updated_at: now() } } });
    }
  }

  // ---- тумблеры (одна запись reader-настроек с одним updated_at) ----
  function setPrefs(p) {
    patch({
      reader: { rtl, mirror, mode: st.reader?.mode ?? "", ...p, updated_at: now() },
    });
  }

  // Хром гаснет через 2 с бездействия и возвращается по движению/клавише —
  // страница должна занимать глаз целиком.
  let chrome = $state(true);
  let chromeTimer;
  function wakeChrome() {
    chrome = true;
    clearTimeout(chromeTimer);
    chromeTimer = setTimeout(() => (chrome = false), 2000);
  }
  // Chromium после КАЖДОГО тапа шлёт синтетический mousemove — и шлёт его
  // ПЕРЕД click. Без этой отсечки он зажигал панель, а идущий следом
  // toggleChrome тут же её гасил: на телефоне панель не появлялась вообще.
  // sourceCapabilities.firesTouchEvents отличает синтетику от живой мыши.
  function onPointerMove(e) {
    if (e.sourceCapabilities?.firesTouchEvents) return;
    wakeChrome();
  }
  // Тап по середине: панель остаётся, пока её не уберут вторым тапом —
  // автопрятание по таймеру здесь только мешало бы попасть в кнопку.
  function toggleChrome() {
    clearTimeout(chromeTimer);
    chrome = !chrome;
  }
  $effect(() => {
    wakeChrome();
    return () => clearTimeout(chromeTimer);
  });

  async function toggleBookmark() {
    if (bookmarked) {
      try {
        st = await invoke("remove_bookmark", { outputRoot, dir: titleDir, key: bmKey });
        onpatch?.(st);
      } catch (e) {
        error = String(e);
      }
    } else {
      patch({
        bookmarks: {
          [bmKey]: { chapter: chapter.key, page, note: "", updated_at: now() },
        },
      });
    }
  }
</script>

<svelte:window onkeydown={onKeydown} />

<!-- svelte-ignore a11y_no_static_element_interactions -->
<div class="reader" onmousemove={onPointerMove}>
  <header class:dim={!chrome}>
    <button class="icon" onclick={onclose} title="Закрыть (Esc)">✕</button>
    <span class="lbl" title={chapter.dir}>{chapter.dir}</span>
    <span class="pos">{String(Math.min(page + 1, pages.length)).padStart(2, "0")} / {String(pages.length).padStart(2, "0")}</span>
    <span class="spacer"></span>
    <!-- На телефоне тумблеры переезжают во вторую строку целым блоком -->
    <span class="tools">
      <button class="icon" class:on={bookmarked} onclick={toggleBookmark} title="Закладка на текущей странице">🔖</button>
      <button
        class="icon"
        class:on={mode === "scroll"}
        onclick={() => setPrefs({ mode: mode === "scroll" ? "pages" : "scroll" })}
        title="Режим: постранично / вертикальный скролл"
      >{mode === "scroll" ? "скролл" : "страницы"}</button>
      <button class="icon" class:on={rtl} onclick={() => setPrefs({ rtl: !rtl })} title="Листание справа-налево">rtl</button>
      <button class="icon" class:on={mirror} onclick={() => setPrefs({ mirror: !mirror })} title="Зеркалировать страницу">🪞</button>
    </span>
  </header>

  {#if busy}
    <p class="center muted">Загружаю…</p>
  {:else if error}
    <p class="center err">{error}</p>
  {:else if !pages.length}
    <p class="center muted">В главе нет страниц.</p>
  {:else if mode === "scroll"}
    <!-- клик по ленте — та же середина экрана: вернуть/убрать панель -->
    <!-- svelte-ignore a11y_click_events_have_key_events, a11y_no_static_element_interactions -->
    <div
      class="scroll"
      bind:this={scrollBox}
      onscroll={onScroll}
      onclick={toggleChrome}
    >
      {#each pages as src, i (src)}
        <img {src} alt={`стр. ${i + 1}`} loading="lazy" class:mirror />
      {/each}
      <button class="next" onclick={(e) => { e.stopPropagation(); finishChapter(); }}>
        {index + 1 < chapters.length ? "Следующая глава →" : "Конец — закрыть"}
      </button>
    </div>
  {:else}
    <!-- клавиатура обрабатывается на window (стрелки/пробел/Esc) -->
    <!-- svelte-ignore a11y_click_events_have_key_events, a11y_no_static_element_interactions -->
    <div class="page" onclick={clickAt} ontouchstart={touchStart} ontouchend={touchEnd}>
      <img src={pages[page]} alt={`стр. ${page + 1}`} class:mirror />
    </div>
  {/if}
</div>

<style>
  /* Читалка всегда «тушь»: страницы светлые, вокруг них должно быть темно
     независимо от темы приложения. */
  .reader {
    position: fixed;
    inset: 0;
    background: #08090c;
    color: #e9eaf0;
    z-index: 10;
    display: flex;
    flex-direction: column;
  }
  header {
    display: flex;
    align-items: center;
    gap: 8px;
    padding: 7px 12px;
    background: #12141b;
    border-bottom: var(--border) solid #2c303d;
    transition: opacity 220ms ease;
  }
  header.dim {
    opacity: 0.18;
  }
  @media (hover: hover) {
    header:hover {
      opacity: 1;
    }
  }
  .tools {
    display: flex;
    align-items: center;
    gap: 8px;
  }
  .lbl {
    font-family: var(--display);
    font-stretch: 87.5%;
    font-weight: 700;
    overflow: hidden;
    text-overflow: ellipsis;
    white-space: nowrap;
    max-width: 45%;
  }
  .pos {
    color: #9096a8;
    white-space: nowrap;
    font-size: 13px;
  }
  .spacer {
    flex: 1;
  }
  header .icon {
    background: transparent;
    border-color: #2c303d;
    color: #9096a8;
    box-shadow: none;
    padding: 4px 10px;
    font-size: 11px;
  }
  /* Только у настоящей мыши: на таче :hover «залипает» после тапа. */
  @media (hover: hover) {
    header .icon:hover:not(:disabled) {
      background: #1b1e28;
      color: #e9eaf0;
      transform: none;
      box-shadow: none;
    }
  }
  header button.on {
    border-color: var(--accent);
    color: var(--accent);
  }
  .page {
    flex: 1;
    display: flex;
    align-items: center;
    justify-content: center;
    overflow: hidden;
    cursor: pointer;
    min-height: 0;
  }
  .page img {
    max-width: 100%;
    max-height: 100%;
    object-fit: contain;
  }
  .scroll {
    flex: 1;
    overflow-y: auto;
    display: flex;
    flex-direction: column;
    align-items: center;
    min-height: 0;
  }
  .scroll img {
    display: block;
    width: min(100%, 820px);
  }
  /* Колонки фона — видно, что включён вертикальный скролл, без подписи */
  .scroll {
    background: repeating-linear-gradient(90deg, transparent 0 39px, rgba(233, 234, 240, 0.05) 39px 40px);
  }
  .page img,
  .scroll img {
    border: var(--border) solid #2c303d;
  }
  .mirror {
    transform: scaleX(-1);
  }
  .next {
    margin: 16px 0 32px;
    padding: 10px 20px;
  }
  .center {
    text-align: center;
    margin-top: 20vh;
  }
  .muted {
    color: #9096a8;
  }
  .err {
    color: var(--crit);
  }

  /* ── Телефон ────────────────────────────────────────────────────────────
     Панель становится накладкой поверх страницы (иначе её появление
     передёргивает вёрстку картинки) и полностью исчезает, когда убрана:
     полупрозрачный хром на тач-экране только сбивает — нажимается то, что
     видно. Вернуть — тапом по середине. */
  @media (max-width: 700px) {
    .reader {
      padding-bottom: var(--safe-b);
    }
    header {
      position: absolute;
      top: 0;
      left: 0;
      right: 0;
      z-index: 2;
      flex-wrap: wrap;
      gap: 6px;
      padding: 6px 8px;
      padding-top: calc(6px + var(--safe-t));
      background: rgba(18, 20, 27, 0.92);
    }
    header.dim {
      display: none;
    }
    .spacer {
      display: none;
    }
    .lbl {
      flex: 1;
      max-width: none;
    }
    /* тумблеры — отдельной строкой во всю ширину */
    .tools {
      flex-basis: 100%;
      justify-content: space-between;
      gap: 6px;
    }
    .tools .icon {
      flex: 1;
      padding: 8px 4px;
    }
    .scroll img {
      border-width: 0;
    }
  }
</style>
