// Логика выбора глав (перенос Title.svelte и sources.js v2) — чистые функции.
import type { AggregatedTitle, ChapterInfo, SourceMatch } from "../ipc/types";

/** Ключ главы как в state.json/ReaderChapter: «<том>-<номер>». */
export const keyOf = (c: Pick<ChapterInfo, "volume" | "number">) => `${c.volume}-${c.number}`;

/** На сайт одно издание с максимумом глав; сортировка по главам убыв. (sources.js v2). */
export function bestPerSource(t: AggregatedTitle): SourceMatch[] {
  const by = new Map<string, SourceMatch>();
  for (const m of t.matches) {
    const cur = by.get(m.result.source_id);
    if (!cur || (m.chapters_count ?? -1) > (cur.chapters_count ?? -1)) by.set(m.result.source_id, m);
  }
  return [...by.values()].sort((a, b) => (b.chapters_count ?? -1) - (a.chapters_count ?? -1));
}

export interface Branch {
  id: string;
  label: string;
  /** «гл. 1–300» */
  range: string;
}

const branchKey = (c: ChapterInfo) => c.branch_id ?? "";

/** Ветки перевода: подпись — команды через запятую, иначе «ветка N» / «без подписи». */
export function branches(chapters: ChapterInfo[]): Branch[] {
  const by = new Map<string, { teams: Set<string>; nums: number[] }>();
  for (const c of chapters) {
    if (!c.branch_id && !c.team) continue; // как в v2: без ветки и без команды — не ветка
    const b = by.get(branchKey(c)) ?? { teams: new Set(), nums: [] };
    if (c.team) b.teams.add(c.team);
    const n = Number(c.number);
    if (Number.isFinite(n)) b.nums.push(n);
    by.set(branchKey(c), b);
  }
  return [...by].map(([id, b]) => ({
    id,
    label: b.teams.size ? [...b.teams].join(", ") : id ? `ветка ${id}` : "без подписи",
    range: b.nums.length ? `гл. ${Math.min(...b.nums)}–${Math.max(...b.nums)}` : "",
  }));
}

/** «auto»: уникальные (том, номер), первая встреча побеждает; иначе — фильтр по ветке. */
export function visibleChapters(chapters: ChapterInfo[], branch: string): ChapterInfo[] {
  if (branch !== "auto") return chapters.filter((c) => branchKey(c) === branch);
  const seen = new Set<string>();
  return chapters.filter((c) => {
    const k = `${c.volume}\u0000${c.number}`;
    if (seen.has(k)) return false;
    seen.add(k);
    return true;
  });
}

/** «360–374», «360-374», «12» → [с, по] (порядок любой); мусор → null. */
export function parseRange(s: string): [number, number] | null {
  const m = s.trim().match(/^(\d+(?:\.\d+)?)\s*(?:[-–—]\s*(\d+(?:\.\d+)?))?$/);
  if (!m) return null;
  const a = Number(m[1]);
  const b = m[2] ? Number(m[2]) : a;
  return [Math.min(a, b), Math.max(a, b)];
}

export const inRange = (c: ChapterInfo, r: [number, number] | null) =>
  !r || (Number(c.number) >= r[0] && Number(c.number) <= r[1]);

/** Главы, которых нет на диске (по ключу «том-номер»). */
export const missing = (chapters: ChapterInfo[], local: Set<string>) => chapters.filter((c) => !local.has(keyOf(c)));

/** Группы по томам в порядке списка (заголовок «Том N» или «Без тома»). */
export function byVolume(chapters: ChapterInfo[]): { volume: string; chapters: ChapterInfo[] }[] {
  const out: { volume: string; chapters: ChapterInfo[] }[] = [];
  for (const c of chapters) {
    const last = out[out.length - 1];
    if (last && last.volume === c.volume) last.chapters.push(c);
    else out.push({ volume: c.volume, chapters: [c] });
  }
  return out;
}

/** Имя главы из имени папки: «Том 42 Глава 374 Пламя у ног» → «Пламя у ног». */
export const chapterName = (dir: string) => dir.replace(/^(Том\s+\S+\s+)?Глава\s+\S+\s*[-–—:.]?\s*/i, "") || "Без имени";

/**
 * Сколько глав этого ПК с какого источника (D65 п.7): по `chapter_sources`
 * manga.json, только главы, что лежат на диске; "" — источник не записан (v2).
 * Самый частый — первым.
 */
export function chapterSources(chapters: { key: string }[], sources: Record<string, string>): [string, number][] {
  const n = new Map<string, number>();
  for (const c of chapters) {
    const s = sources[c.key] ?? "";
    n.set(s, (n.get(s) ?? 0) + 1);
  }
  return [...n].sort((a, b) => b[1] - a[1]);
}
