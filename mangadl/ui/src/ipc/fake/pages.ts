// Страницы фейка: SVG с растром и номером — без внешних картинок.
const W = 800;

function svg(title: string, chapter: string, i: number, tall: boolean): string {
  const h = tall ? 2400 : 1150;
  const panels = tall
    ? [[40, 60, 720, 700], [40, 820, 720, 900], [40, 1780, 720, 560]]
    : [[40, 40, 720, 420], [40, 490, 340, 620], [410, 490, 350, 300], [410, 820, 350, 290]];
  const fill = ["#e9eaf0", "#6d85ff", "#ff5c9e"];
  const rects = panels
    .map(([x, y, w, ph], k) => `<rect x="${x}" y="${y}" width="${w}" height="${ph}" fill="${fill[(i + k) % 3]}" stroke="#0a0b0f" stroke-width="6"/><rect x="${x}" y="${y}" width="${w}" height="${ph}" fill="url(#d)"/>`)
    .join("");
  return `<svg xmlns="http://www.w3.org/2000/svg" width="${W}" height="${h}" viewBox="0 0 ${W} ${h}"><defs><pattern id="d" width="9" height="9" patternUnits="userSpaceOnUse"><circle cx="4.5" cy="4.5" r="1.6" fill="rgba(10,11,15,.45)"/></pattern></defs><rect width="100%" height="100%" fill="#f4f1ea"/>${rects}<text x="${W - 40}" y="${h - 30}" text-anchor="end" font-family="sans-serif" font-size="34" font-weight="700" fill="#0a0b0f">${title} · ${chapter} · ${i + 1}</text></svg>`;
}

export function fakePages(title: string, chapter: string, count: number, tall: boolean): string[] {
  return Array.from({ length: count }, (_, i) => `data:image/svg+xml;charset=utf-8,${encodeURIComponent(svg(title, chapter, i, tall))}`);
}
