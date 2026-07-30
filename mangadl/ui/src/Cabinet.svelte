<script>
  // Кабинет (Ф3): «читаю сейчас» с прогрессом и «Продолжить», бейджи новых
  // глав от трекера, закладки по всем тайтлам, статистика, экспорт/импорт.
  // Данные строго локальные: library_list + state_get + tracker_status.
  import { invoke, convertFileSrc } from "@tauri-apps/api/core";
  import { listen } from "@tauri-apps/api/event";
  import { onMount } from "svelte";

  let { outputRoot, onopen, onenqueue, desktop = true } = $props(); // onopen(dir, resume)

  let rows = $state(null); // [{...LibraryTitle, state}]
  let status = $state(null); // TrackerStatus
  let error = $state("");
  let notice = $state("");
  let checking = $state(false);

  async function load() {
    error = "";
    try {
      const titles = await invoke("library_list", { outputRoot });
      // library_title даёт state + meta (chapter_sources) + скачанные главы —
      // недостающее считается локально, без сети.
      const details = await Promise.all(
        titles.map((t) => invoke("library_title", { outputRoot, dir: t.dir })),
      );
      rows = titles.map((t, i) => {
        const d = details[i];
        const haveKeys = new Set(d.chapters.map((c) => c.key));
        const missing = Object.keys(d.meta?.chapter_sources ?? {}).filter(
          (k) => !haveKeys.has(k),
        );
        // Докачиваемое: есть недостающие метки ИЛИ заглушка без меток, но с
        // привязкой к сайтам — тогда ядро качает best-фолбэком (весь тайтл).
        const needsRestore =
          missing.length > 0 ||
          (!d.chapters.length && Object.keys(d.meta?.sources ?? {}).length > 0);
        return { ...t, state: d.state, missing, needsRestore };
      });
      status = await invoke("tracker_status");
      checking = status.running;
    } catch (e) {
      error = String(e);
      rows = [];
    }
  }
  $effect(() => {
    outputRoot;
    load();
  });

  onMount(() => {
    // Таймер/кнопка могли докачать главы — обновляем карточки и бейджи.
    const un = listen("tracker://done", () => {
      checking = false;
      load();
    });
    return () => un.then((f) => f());
  });

  async function checkNow() {
    notice = "";
    checking = true;
    try {
      await invoke("tracker_check_now", { outputRoot });
    } catch (e) {
      notice = String(e); // «уже идёт» — тоже сюда
    } finally {
      checking = false;
    }
    await load();
  }

  async function doExport() {
    notice = "";
    try {
      const path = await invoke("state_export", { outputRoot });
      if (path) notice = `Экспортировано: ${path}`;
    } catch (e) {
      notice = String(e);
    }
  }

  async function doImport() {
    notice = "";
    try {
      const r = await invoke("state_import", { outputRoot });
      if (!r) return;
      notice = `Импорт: обновлено ${r.merged}, создано ${r.created}${
        r.errors.length ? `, ошибок ${r.errors.length}: ${r.errors.join("; ")}` : ""
      }`;
      await load();
    } catch (e) {
      notice = String(e);
    }
  }

  let restoring = $state(false);
  let pendingPlan = $state(null); // построенный план, ждёт подтверждения

  // «Скачать всё недостающее» (Ф5, решение №18) — двухшагово: сначала план
  // с числом глав (фолбэк-заглушка может означать СОТНИ глав), постановка
  // в очередь — только после явного подтверждения.
  async function restoreAll() {
    restoring = true;
    notice = "";
    pendingPlan = null;
    const jobs = [];
    const warns = [];
    try {
      for (const r of rows.filter((x) => x.needsRestore)) {
        const plan = await invoke("plan_restore", { outputRoot, dir: r.dir });
        jobs.push(...plan.jobs);
        warns.push(...plan.errors);
      }
      const chapters = jobs.reduce((s, j) => s + j.chapters.length, 0);
      if (!jobs.length) {
        notice = `Докачивать нечего${warns.length ? `: ${warns.join("; ")}` : ""}`;
      } else {
        pendingPlan = { jobs, chapters };
        notice = warns.length ? `Предупреждения: ${warns.join("; ")}` : "";
      }
    } catch (e) {
      notice = String(e);
    } finally {
      restoring = false;
    }
  }

  function confirmRestore() {
    for (const j of pendingPlan.jobs) {
      onenqueue({
        title: j.title,
        sourceId: j.source_id,
        mangaId: j.manga_id,
        cover: j.cover_url || null,
        chapters: j.chapters,
      });
    }
    notice = `В очередь поставлено заданий: ${pendingPlan.jobs.length} (${pendingPlan.chapters} гл.)`;
    pendingPlan = null;
  }

  function cover(t) {
    if (t.cover_url) return t.cover_url;
    if (t.cover_page) return convertFileSrc(t.cover_page);
    return "";
  }

  // Бейдж «+N» — докачанные трекером главы последней проверки.
  const badges = $derived(
    Object.fromEntries(
      (status?.reports ?? [])
        .filter((r) => r.downloaded > 0)
        .map((r) => [r.dir, r.downloaded]),
    ),
  );
  const trackerErrors = $derived(
    (status?.reports ?? []).flatMap((r) => r.errors.map((e) => `${r.title || r.dir}: ${e}`)),
  );
  // «Читаю сейчас» — есть прогресс; свежие сверху.
  const reading = $derived(
    (rows ?? [])
      .filter((r) => r.state.progress)
      .sort((a, b) => (b.state.progress.updated_at ?? 0) - (a.state.progress.updated_at ?? 0)),
  );
  // Заглушки импорта: manga.json есть, глав нет — предлагаем докачать.
  const stubs = $derived((rows ?? []).filter((r) => !r.chapters));
  const missingTotal = $derived(
    (rows ?? []).reduce((s, r) => s + (r.missing?.length ?? 0), 0),
  );
  const restorable = $derived((rows ?? []).filter((r) => r.needsRestore));
  const allBookmarks = $derived(
    (rows ?? []).flatMap((r) =>
      Object.entries(r.state.bookmarks ?? {}).map(([key, bm]) => ({
        key: `${r.dir}:${key}`,
        dir: r.dir,
        title: r.title,
        ...bm,
      })),
    ),
  );
  const stats = $derived({
    titles: rows?.length ?? 0,
    chapters: (rows ?? []).reduce((s, r) => s + r.chapters, 0),
    read: (rows ?? []).reduce((s, r) => s + Object.keys(r.state.read ?? {}).length, 0),
    bookmarks: allBookmarks.length,
    tracked: (rows ?? []).filter((r) => r.state.tracked?.value).length,
  });

  function fmtTime(ts) {
    return ts ? new Date(ts * 1000).toLocaleString() : "ещё не было";
  }
</script>

<section class="cabinet">
  <header>
    <h2>Кабинет</h2>
    <span class="muted">
      проверка новых глав: {status?.running || checking ? "идёт…" : fmtTime(status?.last_run)}
    </span>
    <button onclick={checkNow} disabled={checking || status?.running}>🔄 Проверить сейчас</button>
    <!-- Файловый экспорт/импорт живёт только на ПК: на Android диалог отдаёт
         SAF-URI без пути ФС. Логины переносятся строкой (Настройки). -->
    {#if desktop}
      <button onclick={doExport}>⬆ Экспорт</button>
      <button onclick={doImport}>⬇ Импорт</button>
    {/if}
    {#if pendingPlan}
      <button class="confirm" onclick={confirmRestore}>
        ✓ В очередь: {pendingPlan.jobs.length} задан., {pendingPlan.chapters} гл.
      </button>
      <button onclick={() => (pendingPlan = null)}>✕ Отмена</button>
    {:else if restorable.length}
      <button onclick={restoreAll} disabled={restoring}>
        {restoring
          ? "Строю план…"
          : `📥 Скачать всё недостающее${missingTotal ? ` (${missingTotal} гл.)` : ""}`}
      </button>
    {/if}
  </header>
  {#if error}<p class="err">{error}</p>{/if}
  {#if notice}<p class="notice">{notice}</p>{/if}

  {#if rows === null}
    <p class="muted">Загружаю…</p>
  {:else if !rows.length}
    <p class="muted">Библиотека пуста — скачайте что-нибудь во вкладке «Поиск».</p>
  {:else}
    <!-- Сводка кадрами: цифра крупно, подпись мелко — сканируется, не читается -->
    <div class="stats">
      <span class="stat"><b>{stats.titles}</b><i>тайтлов</i></span>
      <span class="stat"><b>{stats.chapters}</b><i>глав скачано</i></span>
      <span class="stat"><b>{stats.read}</b><i>прочитано</i></span>
      <span class="stat"><b>{stats.bookmarks}</b><i>закладок</i></span>
      <span class="stat"><b>{stats.tracked}</b><i>отслеживается</i></span>
    </div>

    <h4>Читаю сейчас</h4>
    {#if !reading.length}
      <p class="muted">Начните читать в «Библиотеке» — тайтл появится здесь.</p>
    {:else}
      <div class="cards">
        {#each reading as r (r.dir)}
          {@const readN = Object.keys(r.state.read ?? {}).length}
          <div class="card panel">
            {#if cover(r)}
              <img src={cover(r)} alt="" loading="lazy" />
            {:else}
              <div class="noimg halftone" aria-hidden="true">漫</div>
            {/if}
            <div class="info">
              <span class="name" title={r.title}>
                {r.title}
                {#if badges[r.dir]}<span class="badge">+{badges[r.dir]}</span>{/if}
              </span>
              <span class="place mono">
                глава {r.state.progress.chapter} · стр. {r.state.progress.page + 1}
              </span>
              {#if r.chapters}
                <!-- Прогресс чтения — закладка, а не проценты в тексте -->
                <span class="readbar" title="прочитано {readN} из {r.chapters}">
                  <i style="width:{Math.round((100 * readN) / r.chapters)}%"></i>
                  <b>{readN} / {r.chapters}</b>
                </span>
              {:else}
                <span class="chip warn">главы не скачаны</span>
              {/if}
              <button
                class="primary"
                onclick={() => onopen(r.dir, true)}
                disabled={!r.chapters}
              >▶ Продолжить</button>
            </div>
          </div>
        {/each}
      </div>
    {/if}

    {#if stubs.length}
      <h4>Не скачаны (после импорта)</h4>
      <ul class="list">
        {#each stubs as r (r.dir)}
          <li>
            <span>📥 {r.title}</span>
            <span class="muted">
              — {r.missing.length
                ? `${r.missing.length} гл. докачаются кнопкой «Скачать всё недостающее»`
                : r.needsRestore
                  ? "скачается целиком кнопкой «Скачать всё недостающее»"
                  : "найдите тайтл в «Поиске», чтобы скачать главы"}
            </span>
          </li>
        {/each}
      </ul>
    {/if}

    {#if allBookmarks.length}
      <h4>Закладки</h4>
      <ul class="list">
        {#each allBookmarks as bm (bm.key)}
          <li>
            <button class="link" onclick={() => onopen(bm.dir, false)}>
              🔖 {bm.title}: глава {bm.chapter}, стр. {bm.page + 1}{bm.note ? ` — ${bm.note}` : ""}
            </button>
          </li>
        {/each}
      </ul>
    {/if}

    {#if trackerErrors.length}
      <details>
        <summary class="muted">Ошибки последней проверки ({trackerErrors.length})</summary>
        <ul class="list">
          {#each trackerErrors as e, i (i)}
            <li class="err">{e}</li>
          {/each}
        </ul>
      </details>
    {/if}
  {/if}
</section>

<style>
  .cabinet {
    display: flex;
    flex-direction: column;
    gap: 10px;
  }
  header {
    display: flex;
    align-items: center;
    gap: 10px;
    flex-wrap: wrap;
  }
  h2 {
    margin: 0;
  }
  h4 {
    margin: 10px 0 2px;
  }
  /* Сводка — ряд кадров с крупными цифрами */
  .stats {
    display: flex;
    flex-wrap: wrap;
    border: var(--border) solid var(--rule);
    background: var(--bg-panel);
  }
  .stat {
    display: flex;
    flex-direction: column;
    padding: 7px 16px;
    border-right: 1px solid var(--rule-soft);
    min-width: 96px;
  }
  .stat:last-child {
    border-right: 0;
  }
  .stat b {
    font-family: var(--mono);
    font-size: 19px;
    font-variant-numeric: tabular-nums;
    line-height: 1.1;
  }
  .stat i {
    font-style: normal;
    font-family: var(--display);
    font-stretch: 75%;
    text-transform: uppercase;
    letter-spacing: 0.12em;
    font-size: 10.5px;
    color: var(--fg-dim);
  }
  .cards {
    display: flex;
    flex-direction: column;
    gap: var(--gutter);
  }
  .card {
    display: flex;
    gap: 12px;
    box-shadow: var(--shadow-hard);
  }
  .card img,
  .noimg {
    width: 74px;
    aspect-ratio: 3 / 4;
    object-fit: cover;
    border: var(--border) solid var(--rule);
    background: var(--bg-sunk);
    flex: none;
  }
  .noimg {
    display: flex;
    align-items: center;
    justify-content: center;
    font-family: var(--display);
    font-size: 26px;
    color: var(--fg-dim);
  }
  .info {
    display: flex;
    flex-direction: column;
    gap: 6px;
    min-width: 0;
    align-items: flex-start;
  }
  .name {
    font-family: var(--display);
    font-stretch: 87.5%;
    font-weight: 700;
    font-size: 16px;
    overflow: hidden;
    text-overflow: ellipsis;
  }
  .place {
    font-size: 12px;
    color: var(--fg-dim);
  }
  /* Закладка прогресса чтения */
  .readbar {
    position: relative;
    display: block;
    width: min(320px, 100%);
    height: 18px;
    border: 1.5px solid var(--rule);
    background: var(--bg-sunk);
    overflow: hidden;
  }
  .readbar i {
    display: block;
    height: 100%;
    background: var(--accent-2);
  }
  .readbar b {
    position: absolute;
    inset: 0;
    display: flex;
    align-items: center;
    justify-content: center;
    font-family: var(--mono);
    font-size: 11px;
    font-weight: 400;
    font-variant-numeric: tabular-nums;
    color: #fff;
    mix-blend-mode: difference;
  }
  .primary {
    align-self: flex-start;
  }
  .list {
    list-style: none;
    margin: 0;
    padding: 0;
    display: flex;
    flex-direction: column;
    gap: 2px;
  }
  .list li {
    display: flex;
    align-items: center;
    gap: 8px;
    min-height: 28px;
  }
  .confirm {
    border-color: var(--ok);
    color: var(--ok);
  }

  @media (max-width: 700px) {
    /* Сводка — сетка 3×2 вместо ряда: пять кадров в строку на телефоне
       превращаются в нечитаемую ленту переносов. */
    .stats {
      display: grid;
      grid-template-columns: repeat(3, 1fr);
    }
    .stat {
      min-width: 0;
      padding: 7px 10px;
      border-bottom: 1px solid var(--rule-soft);
    }
    .stat:nth-child(3n) {
      border-right: 0;
    }
    .stat:nth-last-child(-n + 2) {
      border-bottom: 0;
    }
    .card img,
    .noimg {
      width: 60px;
    }
    .name {
      font-size: 15px;
    }
  }
</style>
