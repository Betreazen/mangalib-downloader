// Каталог фейка для поиска и Тайтла: «Берсерк» по макетам Title/TitleMore
// (5 сайтов, две ветки на ReManga, платная глава), остальные — проще.
import type * as T from "../types";

const NAMES: Record<number, string> = {
  374: "Пламя у ног", 373: "Тень над Эльфхеймом", 372: "Возвращение", 363: "Ранний доступ",
};
export const vol = (n: number) => String(Math.min(42, Math.ceil(n / 9)));

function chapters(from: number, to: number, branch: string | null, team: string, paid: number[] = []): T.ChapterInfo[] {
  const out: T.ChapterInfo[] = [];
  for (let n = to; n >= from; n--)
    out.push({ chapter_id: `${branch}/${n}`, volume: vol(n), number: String(n), name: NAMES[n] ?? "", team, branch_id: branch, paid: paid.includes(n) || undefined });
  return out;
}

interface FakeTitle {
  title: string;
  alt: string[];
  adult?: boolean;
  /** source_id → [глав, ошибка?] */
  sources: Record<string, [number, string?]>;
  details?: T.TitleDetails;
}

export const CATALOG: FakeTitle[] = [
  {
    title: "Берсерк",
    alt: ["Berserk", "ベルセルク"],
    sources: { remanga: [374], mangalib: [372], senkuro: [370], readmanga: [365, "Нужна авторизация на сайте"], mangadex: [0, "Недоступно: лицензия"] },
    details: {
      genres: ["сэйнэн"],
      status: "выпускается",
      author: "Кэнтаро Миура",
      description: "Гатс, наёмник с мечом выше человеческого роста, идёт по следу Гриффита — бывшего друга, который принёс в жертву его отряд ради собственной мечты.",
    },
  },
  { title: "Берсерк обжорства", alt: ["Boushoku no Berserk"], sources: { mangalib: [78], remanga: [76], senkuro: [61] } },
  { title: "Берсерк: Прототип", alt: ["Berserk Prototype"], sources: { mangalib: [1], readmanga: [1] } },
  // Метка 18+ от сайта: при выключенном 18+ скрыт (D14).
  { title: "Берсерк страсти", alt: ["Passion Berserk"], adult: true, sources: { hentailib: [12], mangalib: [12] } },
  { title: "Магическая битва", alt: ["Jujutsu Kaisen"], sources: { remanga: [272], mangalib: [271] } },
  { title: "Дандадан", alt: ["Dandadan"], sources: { mangalib: [172], remanga: [170] } },
  { title: "Поднятие уровня в одиночку", alt: ["Solo Leveling"], sources: { mangalib: [200], remanga: [200], senkuro: [179] } },
  { title: "Провожающая в последний путь Фрирен", alt: ["Sousou no Frieren"], sources: { mangalib: [142], remanga: [140] } },
  { title: "Монстр", alt: ["Monster"], sources: { mangalib: [162] } },
];

export const findTitle = (title: string) => CATALOG.find((t) => t.title === title);

export function aggregated(t: FakeTitle, enriched: boolean): T.AggregatedTitle {
  return {
    key_title: t.title,
    matches: Object.entries(t.sources).map(([source_id, [n]]) => ({
      result: { source_id, manga_id: t.title, title: t.title, alt_titles: t.alt, url: `https://${source_id}.example/${t.title}`, cover: "", chapters_count: null, extra: null, adult: t.adult },
      chapters_count: enriched || source_id === "remanga" ? n : null,
    })),
  };
}

export function fakeChapters(title: string, sourceId: string): T.ChapterInfo[] {
  const t = findTitle(title);
  const n = t?.sources[sourceId]?.[0] ?? 0;
  if (title === "Берсерк" && sourceId === "remanga")
    // Две ветки с пересечением 280–300: «Авто» даёт 374 уникальных.
    return [...chapters(280, 374, "91", "Шайтан-перевод", [363]), ...chapters(1, 300, "84", "Berserk Team")];
  return chapters(1, n, null, "");
}

export function sourceErrors(t: FakeTitle): T.SourceFailure[] {
  return Object.entries(t.sources).flatMap(([source_id, [, e]]) => (e ? [{ source_id, message: e }] : []));
}

// Топ-100 фейка (макет Top): балл и оценки по трём сайтам.
const TOP: [string, number, [number, number][], boolean?][] = [
  ["Берсерк", 9.41, [[9.6, 52000], [9.3, 24000], [9.2, 8000]]],
  ["Бродяга", 9.33, [[9.5, 31000], [9.2, 14000], [9.1, 5000]]],
  ["Провожающая в последний путь Фрирен", 9.27, [[9.4, 44000], [9.3, 20000], [8.9, 9000]]],
  ["Монолог фармацевта", 9.21, [[9.3, 41000], [9.2, 18000], [9.0, 6000]]],
  ["Монстр", 9.18, [[9.4, 22000], [9.0, 7000]]],
  ["Стальной алхимик", 9.12, [[9.3, 35000], [9.1, 12000], [8.9, 4000]]],
  ["Атака титанов", 9.05, [[9.1, 64000], [9.0, 30000], [8.8, 11000]]],
  ["Ван-Пис", 9.01, [[9.2, 58000], [8.9, 25000]]],
  ["Магическая битва", 8.94, [[9.0, 47000], [8.9, 21000], [8.7, 9000]]],
  ["Человек-бензопила", 8.9, [[9.0, 39000], [8.8, 17000]]],
  ["Синяя тюрьма: Блю Лок", 8.86, [[8.9, 28000], [8.8, 15000], [8.6, 5000]]],
  ["Поднятие уровня в одиночку", 8.81, [[8.9, 120000], [8.7, 60000], [8.5, 20000]]],
  ["Дандадан", 8.77, [[8.8, 26000], [8.7, 12000]]],
  ["Ванпанчмен", 8.72, [[8.8, 33000], [8.6, 16000], [8.4, 6000]]],
  ["Берсерк страсти", 8.7, [[8.8, 9000], [8.5, 3000]], true], // 18+: скрыт по умолчанию
];
const SITES = ["mangalib", "remanga", "senkuro"];

export function fakeTop(now: number): T.TopCache {
  const extra = Array.from({ length: 30 }, (_, i): (typeof TOP)[number] => [`Тайтл из топа №${i + 15}`, 8.6 - i * 0.03, [[8.7 - i * 0.03, 9000 - i * 200], [8.5 - i * 0.03, 4000]]]);
  return {
    version: 1,
    updated_at: Math.floor(now / 1000) - 3 * 3600,
    errors: [],
    entries: [...TOP, ...extra].map(([title, score, sites, adult]) => ({
      title,
      norm_title: title.toLowerCase(),
      cover: "",
      score,
      votes: sites.reduce((s, [, v]) => s + v, 0),
      sites: Object.fromEntries(sites.map(([r, v], i) => [SITES[i]!, { rating10: r, votes: v, url: `https://${SITES[i]}.example/${title}` }])),
      adult,
    })),
  };
}
