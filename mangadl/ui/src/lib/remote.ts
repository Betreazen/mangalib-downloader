// Удалённая скачка S4 на стороне фронта — чистые функции. Зеркало
// mangadl-core/remote.rs::select_chapters: получатель сам спрашивает главы у
// сайта и выбирает по намерению команды (она могла пролежать дни).
import type { ChapterInfo, Select } from "../ipc/types";

/** canon_num ядра: «10.0» → «10», «10.50» → «10.5», не-число как есть. */
function canonNum(s: string): string {
  const t = s.trim();
  if (!t.includes(".") || !Number.isFinite(Number(t))) return t;
  return t.replace(/0+$/, "").replace(/\.$/, "") || "0";
}

/** chapter_key ядра: «<том>-<номер>» в каноне (как в inventory keys). */
export const canonKey = (c: Pick<ChapterInfo, "volume" | "number">) => `${canonNum(c.volume)}-${canonNum(c.number)}`;

const num = (s: string) => {
  const n = Number(s.trim());
  return s.trim() && Number.isFinite(n) ? n : Number.MAX_VALUE;
};

/** Главы к скачке по команде: ветка (если задана) → уникальные (том, номер) → select. */
export function selectChapters(chapters: ChapterInfo[], select: Select, branchId?: string | null): ChapterInfo[] {
  const seen = new Set<string>();
  const unique = chapters
    .filter((c) => !branchId || c.branch_id === branchId)
    .filter((c) => {
      const k = canonKey(c);
      if (seen.has(k)) return false;
      seen.add(k);
      return true;
    });
  if (select.kind === "all") return unique;
  if (select.kind === "from") return unique.filter((c) => num(c.number) >= num(select.chapter));
  const want = new Set(select.keys.map((k) => {
    const i = k.indexOf("-");
    return i < 0 ? canonNum(k) : canonKey({ volume: k.slice(0, i), number: k.slice(i + 1) });
  }));
  return unique.filter((c) => want.has(canonKey(c)));
}

/**
 * Маршрут уведомления → адрес экрана. S4 шлёт "title:<uid>" | "about";
 * уведомления фронта (notify_show) — уже готовый "/…". null — не переходить.
 */
export function routeOf(route: string | null | undefined, dirByUid: (uid: string) => string | undefined): string | null {
  if (!route) return null;
  if (route.startsWith("/")) return route;
  if (route === "about") return "/settings/about";
  if (route.startsWith("title:")) {
    const uid = route.slice(6);
    const dir = dirByUid(uid);
    // Нет папки (D60) или библиотека ещё не загружена (холодный старт) — тайтл по uid.
    return dir ? `/title?dir=${encodeURIComponent(dir)}` : `/title?uid=${encodeURIComponent(uid)}`;
  }
  return null;
}

/** «на телефоне» / «на Ноутбук»: предложный падеж только у телефона (имена — как задал пользователь). */
export function onDevice(d: { name: string; platform: string } | undefined): string {
  if (!d) return "на другом устройстве";
  return /android|ios/i.test(d.platform) ? "на телефоне" : `на «${d.name}»`;
}

/** Что перечитать после синка: всё ["s4"], кроме устройств — те ходят на
 *  сервер, а синк во время скачки идёт каждые ~2 с (D65, лимит сервера). */
export const syncInvalidates = (key: readonly unknown[]) => key[0] === "s4" && key[1] !== "devices";
