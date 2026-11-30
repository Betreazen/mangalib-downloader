// Куда ведёт кнопка «Читать/Продолжить» (тайтл, «Моё», Главная): прогресс
// берётся из state тайтла — после входа это проекция аккаунта по uid, т.е.
// он мог прийти синком с другого устройства. Читать можно только скачанное здесь.
import type { LibraryTitleDetail } from "../ipc/types";

export interface ReadTarget {
  href: string;
  /** «Продолжить · гл. 12, стр. 5» | «Читать с гл. 1» */
  label: string;
  /** Короткая подпись для мелких кнопок: «гл. 12» */
  chapter: string;
  resume: boolean;
}

export const readHref = (dir: string, chapterDir: string, page: number) =>
  `/read?dir=${encodeURIComponent(dir)}&ch=${encodeURIComponent(chapterDir)}&p=${page}`;

/** Номер главы из ключа прогресса «<том>-<номер>». */
export const chapterOfKey = (key: string) => key.slice(key.indexOf("-") + 1);

/**
 * Прогресс на скачанной главе → «Продолжить»; глава прогресса не скачана
 * здесь → первая скачанная после неё; прогресса нет → с первой непрочитанной
 * скачанной (или с первой, если прочитано всё).
 * Глав на устройстве нет — null (читать нечего).
 */
export function readTarget(dir: string, d: Pick<LibraryTitleDetail, "state" | "chapters">): ReadTarget | null {
  const list = d.chapters;
  if (list.length === 0) return null;
  const p = d.state.progress;
  const at = p && list.find((c) => c.key === p.chapter);
  if (p && at) {
    return { href: readHref(dir, at.dir, p.page), label: `Продолжить · гл. ${at.number}, стр. ${p.page + 1}`, chapter: `гл. ${at.number}`, resume: true };
  }
  const pn = p ? Number(chapterOfKey(p.chapter)) : NaN;
  const next = (Number.isFinite(pn) ? list.find((c) => Number(c.number) >= pn) : list.find((c) => !d.state.read[c.key])) || list[0]!;
  return { href: readHref(dir, next.dir, 0), label: `Читать с гл. ${next.number}`, chapter: `гл. ${next.number}`, resume: false };
}
