// Общие мелкие утилиты экранов — дубли из компонентов сползаются сюда.
import { convertFileSrc } from "@tauri-apps/api/core";

// Обложка тайтла: url сайта, иначе локальная первая страница, иначе пусто.
export function cover(t) {
  if (t.cover_url) return t.cover_url;
  if (t.cover_page) return convertFileSrc(t.cover_page);
  return "";
}

// Процент для прогресс-баров; total=0 -> 0 (не NaN).
export const pct = (done, total) => (total ? Math.round((100 * done) / total) : 0);

// Unix-секунды -> локальное время; ts=0/null -> подпись-заглушка.
export function fmtTime(ts, empty = "—") {
  return ts ? new Date(ts * 1000).toLocaleString() : empty;
}
