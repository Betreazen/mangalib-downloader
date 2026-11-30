// Фильтр 18+ (D14, спека S2 § 8): одна функция на все экраны. Метка `null`/
// `undefined` = неизвестно — такой тайтл показывается и при выключенном 18+.
import type { SourceMeta } from "../ipc/types";

export const visible = <T extends { adult?: boolean | null }>(items: T[], allowAdult: boolean): T[] =>
  allowAdult ? items : items.filter((i) => i.adult !== true);

/** Источники для search_all: без сайтов целиком 18+, если 18+ выключено. */
export const searchSources = (sources: SourceMeta[], allowAdult: boolean): string[] | null =>
  allowAdult ? null : sources.filter((s) => !s.adult).map((s) => s.id);
