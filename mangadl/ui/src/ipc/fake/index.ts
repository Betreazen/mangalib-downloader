// Фейковый адаптер (спека S2 § 5.3): данные + поведение (задержки, события,
// merge state_patch). Сценарий — `?fake=<имя>` в адресе; состояние живёт до
// перезагрузки страницы.
import type { Adapter, Args, Cmd, Events, Ret } from "../api";
import type * as T from "../types";
import * as C from "./catalog";
import * as D from "./data";
import { fakePages } from "./pages";

export type Scenario =
  | "default"
  | "new-user"
  | "new-user-clean"
  | "denied"
  /** Новый пользователь, вход падает с кодом «offline» (нет связи с сервером). */
  | "new-user-offline"
  | "empty"
  | "offline"
  | "site-errors"
  | "slow"
  | "downloading"
  /** Пришла команда «скачать на этом устройстве» с телефона (S4). */
  | "remote"
  /** «Выйти»: сессия стёрта, но папку аккаунта не удалить (файл занят). */
  | "logout-locked";

export const scenario = (new URLSearchParams(location.search).get("fake") ?? "default") as Scenario;

const now = () => Date.now();
const STILL = new URLSearchParams(location.search).has("still");
/** `&platform=android` — фейк в роли телефона: bootstrap.desktop = false
 * (команды трея при этом есть — на Android это заглушки, как в pc_stubs.rs). */
const PHONE = new URLSearchParams(location.search).get("platform") === "android";
const delay = (ms: number) =>
  new Promise((r) => setTimeout(r, scenario === "slow" ? ms * 10 : ms));

// ---- события ----
type Handler = (p: unknown) => void;
const listeners = new Map<string, Set<Handler>>();
function emit<E extends keyof Events>(event: E, payload: Events[E]) {
  listeners.get(event)?.forEach((fn) => fn(payload));
}

// ---- состояние ----
const signedIn = !scenario.startsWith("new-user") && scenario !== "denied";
const emptyLib = scenario === "empty" || !signedIn;

interface FakeTitle {
  seed: (typeof D.LIBRARY)[number];
  state: T.TitleState;
}

function buildLibrary(): Map<string, FakeTitle> {
  const lib = new Map<string, FakeTitle>();
  if (emptyLib) return lib;
  for (const seed of D.LIBRARY) {
    const read: T.TitleState["read"] = {};
    for (let n = seed.chapters[0]; n <= (seed.read ?? 0); n++)
      read[D.chapterKey(seed, n)] = { updated_at: D.sec(now()) - 86400 };
    const p = seed.progress;
    lib.set(seed.title, {
      seed,
      state: {
        version: 1,
        tracked: seed.tracked ? { value: true, updated_at: D.sec(now()) - 86400 } : null,
        progress: p
          ? { chapter: D.chapterKey(seed, p.chapter), page: p.page, updated_at: D.sec(now() - p.agoMin * 60_000) }
          : null,
        read,
        bookmarks: {},
        reader: null,
      },
    });
  }
  return lib;
}

const library = buildLibrary();
let auth: T.AuthStatus = {
  signed_in: signedIn,
  user: signedIn ? { id: "u1", nick: "kuro" } : null,
  nick: signedIn ? "kuro" : null,
  email: signedIn ? "kuro.reader@gmail.com" : null,
  server: "https://mangadl.local",
  last_sync: signedIn ? now() - 60_000 : null,
  pending: scenario === "offline" ? 3 : 0,
  server_source: "built",
  google_configured: true,
};
// Настройки аккаунта переживают перезагрузку (как БД S1): тест «перезапуск
// сохраняет тему». `?theme=` в адресе — для скриншотов.
const SETTINGS_KEY = "mangadl.fake.settings";
const urlTheme = new URLSearchParams(location.search).get("theme");
let settings: T.SyncedSettings = {
  theme: "dark", makeCbz: false, skipExisting: true, trackerHours: 6, adult: false, reports: true,
  ...JSON.parse(localStorage.getItem(SETTINGS_KEY) ?? "{}"),
  ...(urlTheme === "light" || urlTheme === "dark" ? { theme: urlTheme } : {}),
};
const history: Record<T.HistoryKind, T.HistoryItem[]> = {
  search: emptyLib ? [] : ["берсерк", "магическая битва", "фрирен", "блю лок"].map((q, i) => ({ key: q, value: { q }, updated_at: now() - i * 3_600_000 })),
  recent: emptyLib ? [] : (D.recent(now()) as unknown as T.HistoryItem[]),
};
let cancel = false;
let pause = false;
let loggedOut = false;
const prefs = { tray: true, autostart: false };
// S4: устройства, инвентарь, правила, команды
const revoked = new Set<string>();
const inv = emptyLib ? {} : D.inventory();
const rule: { mode: T.AutoMode } = { mode: "all" };
const flags = new Map<string, boolean>();
const sent: T.Sent[] = [];
// S1 (D60): тайтлы аккаунта без папки на этом ПК — uid → состояние
const noDir = new Map(
  (emptyLib ? [] : D.noDir()).map((t) => {
    const uid = D.uidOf(t.title);
    const state: T.TitleState = {
      version: 1,
      tracked: t.tracked ? { value: true, updated_at: D.sec(now()) - 86400 } : null,
      progress: t.progress ? { chapter: t.progress.chapter, page: t.progress.page, updated_at: D.sec(now() - t.progress.agoMin * 60_000) } : null,
      read: {},
      bookmarks: Object.fromEntries(t.bookmarks.map(([chapter, page, note]) => [`${chapter}:${page}`, { chapter, page, note, updated_at: D.sec(now()) - 3600 }])),
      reader: null,
    };
    const row: { uid: string; title: string; cover_url: string; adult: boolean; state: T.TitleState; updated_at: number } = { uid, title: t.title, cover_url: "", adult: t.adult ?? false, state, updated_at: now() - (t.progress?.agoMin ?? 600) * 60_000 };
    return [uid, row] as const;
  }),
);
/** Итоги команд, присланных «с других устройств» (смотрит e2e). */
export const reports: Record<string, unknown> = {};
(window as unknown as { __fakeReports: typeof reports }).__fakeReports = reports;
/** Для e2e: сколько раз звали каждую команду и «фоновое» событие бэкенда. */
const calls: Record<string, number> = {};
Object.assign(window, { __fakeCalls: calls, __fakeEmit: emit });
// Итоги автоскачки при старте — как событие tracker://auto после синка.
if (signedIn && !emptyLib) setTimeout(() => emit("tracker://auto", D.autoOutcomes()), 0);
const V2_FOUND: T.ImportSummary = { titles: 42, read: 1318, bookmarks: 27, logins: 4, settings: 5, tracked: 12, sites: ["mangalib", "remanga", "readmanga", "comx"], path: "D:\\Manga\\Library", last_used_ms: Date.parse("2026-11-26T20:00:00+03:00") };
const V2_EMPTY: T.ImportSummary = { titles: 0, read: 0, bookmarks: 0, logins: 0, settings: 0, tracked: 0, sites: [], path: "", last_used_ms: null };
const tokens = new Set(["mangalib", "remanga"]);

function chaptersOf(t: FakeTitle): T.ReaderChapter[] {
  const out: T.ReaderChapter[] = [];
  for (let n = t.seed.chapters[0]; n <= t.seed.chapters[1]; n++)
    out.push({ dir: D.chapterDir(t.seed, n), key: D.chapterKey(t.seed, n), volume: t.seed.volume?.(n) ?? "", number: String(n), pages: D.pagesOf(n), bytes: D.pagesOf(n) * 260_000 });
  return out;
}

function lostSources(t: FakeTitle): Record<string, string> {
  const out: Record<string, string> = {};
  for (let n = t.seed.chapters[0]; n <= t.seed.chapters[1]; n++) out[D.chapterKey(t.seed, n)] = t.seed.source;
  const lost = D.LOST[t.seed.title];
  if (lost) for (let n = lost[0]; n <= lost[1]; n++) out[D.chapterKey(t.seed, n)] = t.seed.source;
  return out;
}

function mustTitle(dir: string): FakeTitle {
  const t = library.get(dir);
  if (!t) throw `Тайтл не найден: ${dir}`;
  return t;
}

/** merge по updated_at, как library::merge_states в ядре. */
function mergeState(cur: T.TitleState, patch: Partial<T.TitleState>): T.TitleState {
  const newer = <V extends { updated_at: number } | null>(a: V, b: V | undefined) =>
    b && (!a || b.updated_at >= a.updated_at) ? b : a;
  return {
    ...cur,
    tracked: newer(cur.tracked, patch.tracked),
    progress: newer(cur.progress, patch.progress),
    reader: newer(cur.reader, patch.reader),
    read: { ...cur.read, ...patch.read },
    bookmarks: { ...cur.bookmarks, ...patch.bookmarks },
  };
}

type Handlers = { [K in Cmd]?: (a: Args<K>) => Ret<K> | Promise<Ret<K>> };

const handlers: Handlers = {
  app_bootstrap: () => ({ mode: "", devtools: true, desktop: !PHONE, sources: D.SOURCES }),
  default_output_dir: () => D.FAKE_ROOT,
  // e2e подменяет выбор папки через `__fakePick` (смена папки → перенос библиотеки).
  pick_output_dir: () => (window as unknown as { __fakePick?: string }).__fakePick ?? D.FAKE_ROOT,
  set_output_root: () => null,
  disk_free: () => 412 * 1024 ** 3,
  tray_get: () => prefs.tray,
  tray_set: ({ enabled }) => ((prefs.tray = enabled), null),
  tray_status: () => null,
  autostart_get: () => prefs.autostart,
  autostart_set: ({ enabled }) => ((prefs.autostart = enabled), null),
  notify_show: () => null,
  notify_take_route: () => null,
  update_status: () => ({ current: "3.0.0", available: null, checked_at: D.sec(now()) - 3 * 3600, configured: true }),
  update_check: async () => {
    await delay(600);
    return { current: "3.0.0", available: "3.0.1", notes: "Исправления читалки", checked_at: D.sec(now()), configured: true };
  },
  update_install: async () => {
    for (const d of [30, 70, 100]) {
      emit("update://progress", { downloaded: d, total: 100 });
      await delay(200);
    }
    return null;
  },

  library_list: async () => {
    await delay(60);
    return [...library.values()].map((t) => ({
      dir: t.seed.title,
      title: t.seed.title,
      cover_url: "",
      cover_page: null,
      chapters: t.seed.chapters[1] - t.seed.chapters[0] + 1,
      adult: t.seed.adult ?? null,
    }));
  },
  library_title: async ({ dir }) => {
    await delay(40);
    const t = mustTitle(dir);
    return {
      meta: { version: 1, uid: D.uidOf(t.seed.title), title: t.seed.title, norm_title: t.seed.title.toLowerCase(), sources: { [t.seed.source]: t.seed.title }, cover_url: "", chapter_sources: lostSources(t) },
      state: t.state,
      chapters: chaptersOf(t),
    };
  },
  // D65 п.3: папка уходит, состояние остаётся в аккаунте — тайтл в «Не на этом ПК».
  // Перенос библиотеки: размер — из сида; e2e задаёт `__fakeMoveFail`, чтобы проверить ошибку.
  library_move_plan: ({ from, to }) => {
    const norm = (p: string) => p.replace(/[\\/]+$/, "").toLowerCase();
    if (norm(from) === norm(to)) throw "Новая папка совпадает с текущей.";
    if (norm(to).startsWith(`${norm(from)}\\library`)) throw `Нельзя перенести библиотеку внутрь неё самой (и наоборот): ${to}`;
    const all = [...library.values()].flatMap(chaptersOf);
    return { titles: library.size, files: all.reduce((n, c) => n + c.pages, 0), bytes: all.reduce((n, c) => n + c.bytes, 0), needs_copy: true, free_bytes: 412 * 1024 ** 3 };
  },
  library_move: async (args) => {
    const plan = handlers.library_move_plan!(args) as T.MovePlan;
    const steps = 5;
    for (let i = 1; i <= steps; i++) {
      await delay(250);
      if (i === 3 && (window as unknown as { __fakeMoveFail?: string }).__fakeMoveFail)
        throw (window as unknown as { __fakeMoveFail: string }).__fakeMoveFail;
      emit("library://move", {
        done_bytes: Math.round((plan.bytes * i) / steps),
        total_bytes: plan.bytes,
        done_files: Math.round((plan.files * i) / steps),
        total_files: plan.files,
        current: i < steps ? `Берсерк\\Том 1 Глава ${i}\\001.jpg` : "",
      });
    }
    return { renamed: false, titles: plan.titles, files: plan.files, bytes: plan.bytes, skipped: 0, conflicts: [], kept: [], cleanup_errors: [] };
  },
  library_delete_title: async ({ dir }) => {
    await delay(120);
    const t = mustTitle(dir);
    library.delete(dir);
    if (signedIn) {
      const uid = D.uidOf(t.seed.title);
      noDir.set(uid, { uid, title: t.seed.title, cover_url: "", adult: t.seed.adult ?? false, state: t.state, updated_at: now() });
    }
    return null;
  },
  // «Ванпанчмен» — вебтун: высокие страницы и webtoon=true (тост и вертикальный режим).
  reader_pages: async ({ dir, chapterDir }) => {
    await delay(80);
    const t = mustTitle(dir);
    const ch = chaptersOf(t).find((c) => c.dir === chapterDir);
    if (!ch) throw `Глава не найдена: ${chapterDir}`;
    const webtoon = dir === "Ванпанчмен";
    return { pages: fakePages(dir, `гл. ${ch.number}`, webtoon ? 6 : ch.pages, webtoon), webtoon };
  },
  state_get: ({ dir }) => mustTitle(dir).state,
  state_patch: ({ dir, patch }) => {
    const t = mustTitle(dir);
    t.state = mergeState(t.state, patch);
    return t.state;
  },
  remove_bookmark: ({ dir, key }) => {
    const t = mustTitle(dir);
    const { [key]: _, ...rest } = t.state.bookmarks;
    t.state = { ...t.state, bookmarks: rest };
    return t.state;
  },

  tracker_status: () => ({ running: false, last_run: emptyLib ? null : D.sec(now() - 14 * 60_000), reports: emptyLib ? [] : D.trackReports() }),
  tracker_check_now: async () => {
    await delay(800);
    emit("tracker://done", []);
    return [];
  },
  search_all: async ({ query, sourceIds }) => {
    await delay(scenario === "site-errors" ? 1400 : 700);
    const q = query.trim().toLowerCase();
    const titles = C.CATALOG.filter((t) => [t.title, ...t.alt].some((n) => n.toLowerCase().includes(q)))
      .map((t) => C.aggregated(t, false))
      .map((a) => ({ ...a, matches: a.matches.filter((m) => !sourceIds || sourceIds.includes(m.result.source_id)) }))
      .filter((a) => a.matches.length > 0);
    const errors = scenario === "site-errors"
      ? ["readmanga", "comx", "mangabuff", "mangapoisk"].map((source_id) => ({ source_id, message: "Сайт не ответил за 15 с" }))
      : [];
    return { titles, errors };
  },
  enrich_title: async ({ title }) => {
    await delay(400);
    const t = C.findTitle(title.key_title);
    if (!t) return { title, errors: [] };
    const full = C.aggregated(t, true);
    const ids = new Set(title.matches.map((m) => m.result.source_id));
    return { title: { ...full, matches: full.matches.filter((m) => ids.has(m.result.source_id)) }, errors: C.sourceErrors(t) };
  },
  // Задержка зависит от сайта: MangaLib отвечает позже ReManga — e2e проверяет,
  // что поздний ответ старого источника не подменяет главы нового (спека § 6.1).
  get_chapters: async ({ sourceId, mangaId }) => {
    await delay(sourceId === "mangalib" ? 900 : 250);
    const err = C.findTitle(mangaId)?.sources[sourceId]?.[1];
    if (err) throw err;
    return C.fakeChapters(mangaId, sourceId);
  },
  title_details: ({ mangaId }) => {
    const d = C.findTitle(mangaId)?.details;
    if (!d) throw "описания нет";
    return d;
  },
  plan_restore: async ({ dir }) => {
    await delay(200);
    const lost = D.LOST[dir];
    const t = library.get(dir);
    if (lost || (t && t.seed.chapters[1] < t.seed.chapters[0])) {
      const [a, b] = lost ?? [1, 142];
      const chapters = Array.from({ length: b - a + 1 }, (_, i) => ({ chapter_id: String(a + i), volume: "", number: String(a + i), name: "", team: "", branch_id: null }));
      return { jobs: [{ source_id: t?.seed.source ?? "mangalib", manga_id: dir, title: dir, cover_url: "", chapters }], errors: [] };
    }
    // Новые главы трекера: следующая после последней скачанной.
    const n = (t?.seed.chapters[1] ?? 0) + 1;
    return {
      jobs: [{ source_id: t?.seed.source ?? "mangalib", manga_id: dir, title: dir, cover_url: "", chapters: [{ chapter_id: String(n), volume: "", number: String(n), name: "", team: "", branch_id: null }] }],
      errors: [],
    };
  },
  top_get: () => (emptyLib ? null : C.fakeTop(now())),
  top_refresh: async () => {
    await delay(1500);
    return { ...C.fakeTop(now()), updated_at: D.sec(now()) };
  },
  history_remove: ({ kind, key }) => {
    history[kind] = key ? history[kind].filter((h) => h.key !== key) : [];
    return null;
  },
  // S1 (D60): тайтлы аккаунта без папки
  titles_without_dir: () =>
    [...noDir.values()].map(({ uid, title, cover_url, adult, state, updated_at }) => ({ uid, title, cover_url, adult, tracked: !!state.tracked?.value, progress: state.progress, updated_at })),
  state_by_uid: ({ uid }) => {
    const t = noDir.get(uid);
    if (!t) throw "тайтл не найден";
    return { uid, meta: { title: t.title, cover_url: t.cover_url, adult: t.adult, sources: {} }, state: t.state };
  },
  state_patch_uid: ({ uid, patch }) => {
    const t = noDir.get(uid)!;
    t.state = { ...t.state, ...patch };
    return t.state;
  },
  remove_bookmark_uid: ({ uid, key }) => {
    const t = noDir.get(uid)!;
    const { [key]: _gone, ...bookmarks } = t.state.bookmarks;
    t.state = { ...t.state, bookmarks };
    return t.state;
  },
  // «Убрать из Моё» — тайтл уходит из аккаунта (и «Недавно смотрел» по названию).
  title_forget: ({ uid }) => {
    const title = noDir.get(uid)?.title;
    noDir.delete(uid);
    if (title) history.recent = history.recent.filter((h) => (h.value as { title?: string }).title !== title);
    return null;
  },
  // S4-03
  devices_list: () => (signedIn ? D.devices(now(), PHONE).filter((d) => !revoked.has(d.id)) : []),
  device_revoke: ({ id }) => (revoked.add(id), null),
  inventory_all: () =>
    Object.fromEntries(Object.entries(inv).map(([uid, list]) => [uid, list.map(({ segments: _s, keys: _k, ...e }) => e)])),
  inventory_title: ({ uid }) => inv[uid] ?? [],
  autodl_rule_get: () => rule.mode,
  autodl_rule_set: ({ mode }) => ((rule.mode = mode), null),
  autodl_title_get: ({ uid }) => flags.get(uid) ?? null,
  autodl_title_set: ({ uid, on }) => (on == null ? flags.delete(uid) : flags.set(uid, on), null),
  remote_download: ({ target, job }) => {
    const id = `cmd-${sent.length + 1}`;
    const s: T.Sent = { id, command: { ...job, cover_url: job.cover_url ?? "", target, from: "dev-pc", created_at: now() }, status: null };
    sent.unshift(s);
    // «Устройство» принимает и докладывает: принято → готово. Новые объекты, а
    // не мутация: иначе structural sharing React Query не увидит изменения.
    const put = (status: T.CommandStatus) => {
      const i = sent.findIndex((x) => x.id === id);
      sent[i] = { ...sent[i]!, status };
      emit("remote://state", sent[i]!);
    };
    setTimeout(() => put({ state: "accepted", at: now() }), 400);
    setTimeout(() => put({ state: "done", done: 3, at: now() }), 1600);
    return id;
  },
  remote_commands_sent: ({ uid }) => sent.filter((s) => !uid || s.command.uid === uid),
  remote_command_cancel: ({ id }) => {
    const i = sent.findIndex((x) => x.id === id);
    if (i >= 0) sent[i] = { ...sent[i]!, status: { state: "cancelled", at: now() } };
    return null;
  },
  remote_commands_pending: () =>
    scenario === "remote"
      ? [{ id: "in-1", command: { target: "dev-pc", from: "dev-phone", uid: D.uidOf("Берсерк"), title: "Берсерк", cover_url: "", source_id: "remanga", manga_id: "Берсерк", select: { kind: "from", chapter: "374" }, created_at: now() - 60_000 } }]
      : [],
  remote_command_report: ({ id, report }) => ((reports[id] = report), null),

  download_chapters: async ({ mangaTitle, chapters }) => {
    cancel = false;
    pause = false;
    const report: T.DownloadReport = { manga_title: mangaTitle, chapters_done: 0, chapters_failed: 0, chapters_locked: 0, chapters_unreleased: 0, chapters_skipped: 0, errors: [], output_dir: mangaTitle, cancelled: false, paused: false, chapters_remaining: 0 };
    for (let c = 0; c < chapters.length; c++) {
      // Как в ядре: пауза смотрится только между главами.
      if (pause && !cancel) return { ...report, paused: true, chapters_remaining: chapters.length - c };
      const total = D.pagesOf(Number(chapters[c]?.number) || c);
      // Первая глава стартует с середины: Главная по макету «стр. 13 / 21».
      for (let p = c === 0 ? 13 : 0; p <= total; p++) {
        if (cancel) return { ...report, cancelled: true, chapters_remaining: chapters.length - c };
        emit("download://progress", { message: `Глава ${chapters[c]?.number}`, chapters_done: c, chapters_total: chapters.length, pages_done: p, pages_total: total });
        // ?still — замереть после первого события: стабильные снимки (e2e, отчёты).
        if (STILL) await new Promise(() => {});
        await delay(250);
      }
      report.chapters_done++;
    }
    return report;
  },
  cancel_download: () => {
    cancel = true;
    return null;
  },
  pause_download: () => {
    pause = true;
    return null;
  },

  // S1
  auth_status: () => auth,
  auth_login: async () => {
    await delay(1200);
    if (scenario === "denied") {
      emit("auth://done", { ok: false, error: "Аккаунт не допущен — напиши администратору", needs_nick: false });
      return null;
    }
    if (scenario === "new-user-offline") {
      emit("auth://done", { ok: false, error: "offline", needs_nick: false });
      return null;
    }
    auth = { ...auth, signed_in: true, user: { id: "u1", nick: null }, last_sync: now() };
    emit("auth://done", { ok: true, error: null, needs_nick: true });
    return null;
  },
  auth_cancel: () => {
    emit("auth://done", { ok: false, error: "вход отменён", needs_nick: false });
    return null;
  },
  auth_logout: ({ force }) => {
    if (scenario === "offline" && !force) throw `unsynced:${auth.pending}`;
    auth = { ...auth, signed_in: false, user: null, nick: null };
    loggedOut = true;
    // Как на Windows, когда БД аккаунта ещё держит идущий синк: сессия уже стёрта.
    if (scenario === "logout-locked") throw "не удалось удалить данные аккаунта: файл занят";
    return null;
  },
  set_nick: async ({ nick }) => {
    await delay(300);
    if (nick.toLowerCase() === "admin") throw "этот ник уже занят";
    if (!/^[A-Za-zА-Яа-яЁё0-9_]{3,24}$/.test(nick)) throw "3–24 символа: буквы, цифры, _";
    auth = { ...auth, nick, user: { id: "u1", nick } };
    return nick;
  },
  sync_now: async () => {
    await delay(500);
    if (scenario === "offline") {
      emit("sync://done", { pulled: 0, pushed: 0, error: "offline" });
      return null;
    }
    auth = { ...auth, last_sync: now(), pending: 0 };
    emit("sync://done", { pulled: 2, pushed: 0, error: null });
    return null;
  },
  settings_get: () => settings,
  settings_patch: ({ patch }) => {
    settings = { ...settings, ...patch };
    localStorage.setItem(SETTINGS_KEY, JSON.stringify(settings));
    return settings;
  },
  history_list: ({ kind }) => history[kind],
  history_push: ({ kind, key, value }) => {
    history[kind] = [{ key, value: value as Record<string, unknown>, updated_at: now() }, ...history[kind].filter((h) => h.key !== key)].slice(0, 50);
    return null;
  },
  import_v2_scan: () => (scenario === "new-user-clean" ? V2_EMPTY : V2_FOUND),
  nick_check: async ({ nick }) => {
    await delay(150);
    if (!/^[A-Za-zА-Яа-яЁё0-9_]{3,24}$/.test(nick)) return { available: false, error: "3–24 символа: буквы, цифры и _" };
    return nick.toLowerCase() === "admin" ? { available: false, error: "этот ник уже занят" } : { available: true, error: null };
  },
  history_clear: ({ kind }) => {
    const n = history[kind].length;
    history[kind] = [];
    return n;
  },
  token_sources: () =>
    D.SOURCES.map((s) => ({
      source_id: s.id,
      origin: tokens.has(s.id) ? ("personal" as const) : s.id === "remanga" || s.id === "yaoilib" ? ("master" as const) : ("none" as const),
      ...(s.id === "readmanga" ? { device_local: true } : {}),
    })),
  import_v2_file: async () => {
    await delay(400);
    return { ...V2_EMPTY, titles: 3, read: 120, bookmarks: 2, path: "D:\\mangadl-state.json" };
  },
  import_v2_apply: async () => {
    await delay(900);
    return V2_FOUND;
  },
  list_tokens: () => [...tokens],
  save_token: ({ sourceId }) => {
    tokens.add(sourceId);
    return null;
  },
  clear_token: ({ sourceId }) => {
    tokens.delete(sourceId);
    return null;
  },
  // Окно входа: «пользователь вошёл» через полсекунды — как token_capture.
  open_login: ({ sourceId }) => {
    setTimeout(() => {
      tokens.add(sourceId);
      // Как finish_capture: проверка сразу после захвата.
      logins.set(sourceId, { source_id: sourceId, state: "valid", checked_at: now() });
      emit("token://captured", sourceId);
      emit("login://state", [...logins.values()]);
    }, 500);
    return null;
  },
  dev_doctor: async () => {
    await delay(600);
    return D.SOURCES.map((s, i) => ({ id: s.id, status: s.status, ms: 300 + i * 40, skipped: s.id === "inkstory", ok: s.id !== "comx", verified_failure: false, message: s.id === "comx" ? "403 за Cloudflare" : "ok" }));
  },
  dev_run_site_test: async ({ sourceId }) => {
    await delay(500);
    return { source_id: sourceId, error: null, steps: [{ name: "search", ms: 420, ok: true, detail: "3 тайтла" }, { name: "chapters", ms: 310, ok: true, detail: "374 главы" }], titles_found: 3, chapters_found: 374, pages_found: 0, detected_format: null, branches: ["84"], sample_page_urls: [], first_page_preview_b64: null };
  },
  login_sources: () => ["mangalib", "remanga", "comx", "readmanga", "hentailib", "yaoilib"],
  login_states: () =>
    D.SOURCES.map(
      (s) => logins.get(s.id) ?? { source_id: s.id, state: LOGIN_SITES.includes(s.id) ? ("unknown" as const) : ("not_needed" as const), reason: "ещё не проверяли", checked_at: 0 },
    ),
  login_check: async ({ sources }) => {
    await delay(300);
    for (const s of D.SOURCES) if (!sources || sources.includes(s.id)) logins.set(s.id, fakeLogin(s.id));
    const rows = [...logins.values()];
    emit("login://state", rows);
    return rows;
  },
};

// Входы (D65): как mangadl_core::login — вход нужен только части сайтов;
// ReManga у фейка «протух», остальные с токеном действуют.
const LOGIN_SITES = ["mangalib", "yaoilib", "hentailib", "remanga", "comx"];
const logins = new Map<string, T.LoginRow>();
function fakeLogin(id: string): T.LoginRow {
  const checked_at = now();
  if (!LOGIN_SITES.includes(id)) return { source_id: id, state: "not_needed", checked_at };
  if (!tokens.has(id)) return { source_id: id, state: "missing", checked_at };
  if (id === "remanga") return { source_id: id, state: "expired", checked_at };
  return { source_id: id, state: "valid", account: id === "mangalib" ? "neko" : undefined, checked_at };
}
const NEEDS_SIGN_IN = new Set<string>([
  "auth_logout", "set_nick", "nick_check", "sync_now", "import_v2_apply", "import_v2_file",
  "history_push", "history_list", "history_remove", "history_clear", "settings_get", "settings_patch",
  "state_by_uid", "titles_without_dir", "state_patch_uid", "remove_bookmark_uid", "title_forget",
]);

export const fakeAdapter: Adapter = {
  async call(cmd, args) {
    const h = handlers[cmd] as ((a: typeof args) => unknown) | undefined;
    if (!h) throw `фейк: команда ${cmd} ещё не реализована`;
    calls[cmd] = (calls[cmd] ?? 0) + 1;
    // Как S1 (account_hub::require): после выхода команды аккаунта — not_signed_in
    // (до входа фейк их терпит: сценарии онбординга открывают шаги напрямую).
    if (loggedOut && !auth.signed_in && NEEDS_SIGN_IN.has(cmd)) throw "not_signed_in";
    // Ответ через микрозадачу — как настоящий IPC, асинхронно.
    await Promise.resolve();
    return h(args) as never;
  },
  on(event, fn) {
    const set = listeners.get(event) ?? new Set();
    set.add(fn as Handler);
    listeners.set(event, set);
    return () => set.delete(fn as Handler);
  },
  has: () => true,
};
