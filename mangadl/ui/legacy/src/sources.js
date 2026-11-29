// Одно совпадение на сайт. Один сайт может вернуть несколько изданий тайтла
// (MangaDex: основной/цветной/deluxe) — для пикера и счётчиков берём по одному,
// самое полное (макс. глав), и сортируем по убыванию глав.
export function bestPerSource(matches) {
  const by = new Map();
  for (const m of matches) {
    const cur = by.get(m.result.source_id);
    if (!cur || (m.chapters_count ?? 0) > (cur.chapters_count ?? 0)) {
      by.set(m.result.source_id, m);
    }
  }
  return [...by.values()].sort(
    (a, b) => (b.chapters_count ?? 0) - (a.chapters_count ?? 0),
  );
}
