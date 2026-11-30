// «Недавно смотрел»: одна карточка на тайтл. Запись пишется по ключу
// `источник:id` лучшего источника, а лучший у тайтла меняется (другой сайт,
// после скачки) — без склейки один тайтл висел в ленте 2–3 раза.
import type { HistoryItem, RecentValue } from "../ipc/types";

/** Тайтл, который знаем: из библиотеки ПК (uid или папка) или из аккаунта (uid). */
export interface KnownTitle {
  id: string;
  title: string;
  sources?: Record<string, string>;
}

const norm = (s: string) => s.trim().toLowerCase();

/** Ключ тайтла записи: известный тайтл по источнику, затем по названию; иначе само название. */
export function recentIdent(v: RecentValue, known: KnownTitle[]): string {
  const k = known.find((t) => t.sources?.[v.source_id] === v.manga_id) ?? known.find((t) => norm(t.title) === norm(v.title));
  return k ? `id:${k.id}` : `t:${norm(v.title)}`;
}

/**
 * Самая свежая запись на тайтл. `stale` — ключи старых дублей известных
 * тайтлов (их можно удалить); совпадения только по названию лишь прячем:
 * у двух разных тайтлов бывает одно имя.
 */
export function dedupeRecent<T extends HistoryItem<RecentValue>>(items: T[], known: KnownTitle[]): { list: T[]; stale: string[] } {
  const seen = new Set<string>();
  const list: T[] = [];
  const stale: string[] = [];
  for (const h of [...items].sort((a, b) => b.updated_at - a.updated_at)) {
    const id = recentIdent(h.value, known);
    if (!seen.has(id)) {
      seen.add(id);
      list.push(h);
    } else if (id.startsWith("id:")) stale.push(h.key);
  }
  return { list, stale };
}
