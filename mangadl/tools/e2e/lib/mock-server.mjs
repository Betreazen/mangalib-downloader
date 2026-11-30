// Mock-сайт для E2E: отвечает по протоколу mock-источника ядра
// (crates/mangadl-core/src/sources/mock.rs) и раздаёт PNG-страницы.
// Каталог — обычный объект: сценарий может подсунуть свой.
import http from "node:http";
import zlib from "node:zlib";

/**
 * Каталог по умолчанию: «Тестовая манга E2E» — 3 главы по 3 страницы, глава 3
 * платная; «Взрослый тайтл E2E» — с меткой 18+ (`adult`, D14) для фильтра S2.
 */
export const DEFAULT_CATALOG = {
  titles: [
    {
      id: "e2e-1",
      title: "Тестовая манга E2E",
      alt_titles: ["E2E Test Manga"],
      chapters: [
        { number: "1", name: "Начало", pages: 3 },
        { number: "2", name: "Продолжение", pages: 3 },
        { number: "3", name: "Платная", pages: 3, locked: true },
      ],
    },
    {
      id: "e2e-adult",
      title: "Взрослый тайтл E2E",
      alt_titles: ["Adult E2E"],
      adult: true,
      chapters: [{ number: "1", name: "18+", pages: 2 }],
    },
    {
      // Для скачки в фоне (спека S5 § 10.3 п. 3): 40 глав по 2 страницы.
      id: "e2e-long",
      title: "Длинный тайтл E2E",
      alt_titles: ["Long E2E"],
      chapters: Array.from({ length: 40 }, (_, i) => ({ number: String(i + 1), name: "", pages: 2 })),
    },
  ],
};

/** PNG w×h одного цвета (r,g,b) — без зависимостей, zlib из stdlib. */
export function png(w, h, [r, g, b]) {
  const row = Buffer.alloc(1 + w * 3);
  for (let x = 0; x < w; x++) row.set([r, g, b], 1 + x * 3);
  const raw = Buffer.concat(Array.from({ length: h }, () => row));
  const chunk = (type, data) => {
    const len = Buffer.alloc(4);
    len.writeUInt32BE(data.length);
    const td = Buffer.concat([Buffer.from(type), data]);
    const crc = Buffer.alloc(4);
    crc.writeUInt32BE(zlib.crc32(td));
    return Buffer.concat([len, td, crc]);
  };
  const ihdr = Buffer.alloc(13);
  ihdr.writeUInt32BE(w, 0);
  ihdr.writeUInt32BE(h, 4);
  ihdr.set([8, 2, 0, 0, 0], 8); // 8 бит, RGB
  return Buffer.concat([
    Buffer.from([0x89, 0x50, 0x4e, 0x47, 0x0d, 0x0a, 0x1a, 0x0a]),
    chunk("IHDR", ihdr),
    chunk("IDAT", zlib.deflateSync(raw)),
    chunk("IEND", Buffer.alloc(0)),
  ]);
}

const PALETTE = [
  [200, 60, 60],
  [60, 160, 80],
  [60, 90, 200],
  [220, 180, 40],
];

/**
 * Поднять mock-сервер. `port: 0` — свободный порт.
 * Возвращает { url, hits, close() }; `hits` — журнал запросов (для проверок).
 */
export async function startMockServer({ port = 0, catalog = DEFAULT_CATALOG } = {}) {
  const hits = [];
  let base = "";
  const json = (res, code, body) => {
    res.writeHead(code, { "content-type": "application/json; charset=utf-8", connection: "close" });
    res.end(JSON.stringify(body));
  };
  const findTitle = (id) => catalog.titles.find((t) => t.id === id);
  const chapterId = (ch) => `c${ch.number}`;

  const server = http.createServer((req, res) => {
    // Ссылки строим от адреса, по которому пришли: эмулятор ходит через 10.0.2.2.
    const origin = req.headers.host ? `http://${req.headers.host}` : base;
    const url = new URL(req.url, origin);
    const seg = url.pathname.split("/").filter(Boolean).map(decodeURIComponent);
    hits.push(url.pathname + url.search);

    if (seg[0] === "search") {
      const q = (url.searchParams.get("q") ?? "").toLowerCase();
      const found = catalog.titles.filter((t) =>
        [t.title, ...(t.alt_titles ?? [])].some((n) => n.toLowerCase().includes(q)),
      );
      return json(
        res,
        200,
        found.map((t) => ({
          source_id: "mock",
          manga_id: t.id,
          title: t.title,
          alt_titles: t.alt_titles ?? [],
          url: `${origin}/title/${t.id}`,
          cover: `${origin}/img/cover/${t.id}.png`,
          chapters_count: null,
          adult: t.adult ?? null,
          extra: null,
        })),
      );
    }
    const t = seg[0] === "manga" ? findTitle(seg[1]) : null;
    if (t && seg[2] === "chapters") {
      return json(
        res,
        200,
        t.chapters.map((ch) => ({
          chapter_id: chapterId(ch),
          volume: ch.volume ?? "1",
          number: ch.number,
          name: ch.name ?? "",
          team: ch.team ?? "E2E Team",
          branch_id: null,
        })),
      );
    }
    if (t && seg[2] === "chapter" && seg[4] === "pages") {
      const ch = t.chapters.find((c) => chapterId(c) === seg[3]);
      if (!ch) return json(res, 404, { error: "нет главы" });
      if (ch.locked) return json(res, 402, { error: "платная" });
      if (ch.unreleased) return json(res, 425, { error: "не вышла" });
      return json(
        res,
        200,
        Array.from({ length: ch.pages }, (_, i) => ({
          index: i + 1,
          url: `${origin}/img/page/${t.id}/${ch.number}/${i + 1}.png`,
          headers: {},
        })),
      );
    }
    // Обновления APK (S5 § 9): latest.json с записями android-* и сам «APK».
    if (seg[0] === "update" && seg[1] === "latest.json") {
      const apk = { url: `${origin}/update/MangaDL-99.0.0.apk` };
      return json(res, 200, {
        version: "99.0.0",
        notes: "E2E-обновление",
        platforms: { "android-x86_64": apk, "android-aarch64": apk },
      });
    }
    if (seg[0] === "update" && seg[1]?.endsWith(".apk")) {
      res.writeHead(200, { "content-type": "application/vnd.android.package-archive", connection: "close" });
      return res.end("not a real apk");
    }
    if (seg[0] === "img") {
      const n = Number(seg.at(-1).replace(".png", "")) || 0;
      res.writeHead(200, { "content-type": "image/png", connection: "close" });
      return res.end(png(seg[1] === "cover" ? 300 : 600, seg[1] === "cover" ? 420 : 860, PALETTE[n % 4]));
    }
    json(res, 404, { error: "нет такого пути", path: url.pathname });
  });

  await new Promise((ok) => server.listen(port, "127.0.0.1", ok));
  base = `http://127.0.0.1:${server.address().port}`;
  return { url: base, hits, close: () => new Promise((ok) => server.close(ok)) };
}
