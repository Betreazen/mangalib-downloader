// «Докачать недостающее» (перенос Cabinet.svelte v2): главы, что когда-то
// скачивались (chapter_sources в manga.json), а сейчас их нет на диске.
import type { LibraryTitleDetail } from "../ipc/types";

export function missingKeys(d: LibraryTitleDetail): string[] {
  const have = new Set(d.chapters.map((c) => c.key));
  return Object.keys(d.meta?.chapter_sources ?? {}).filter((k) => !have.has(k));
}

/** Нужен план: потерянные главы ИЛИ глав нет совсем, но источники известны (импорт v2). */
export const needsRestore = (d: LibraryTitleDetail) =>
  missingKeys(d).length > 0 || (d.chapters.length === 0 && Object.keys(d.meta?.sources ?? {}).length > 0);
