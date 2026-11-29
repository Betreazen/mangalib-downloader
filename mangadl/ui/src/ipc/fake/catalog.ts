// Каталог фейка для поиска и Тайтла: «Берсерк» по макетам Title/TitleMore
// (5 сайтов, две ветки на ReManga, платная глава), остальные — проще.
import type * as T from "../types";

const NAMES: Record<number, string> = {
  374: "Пламя у ног", 373: "Тень над Эльфхеймом", 372: "Возвращение", 363: "Ранний доступ",
};
const vol = (n: number) => String(Math.min(42, Math.ceil(n / 9)));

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
    adult: true,
    sources: { remanga: [374], mangalib: [372], senkuro: [370], readmanga: [365, "Нужна авторизация на сайте"], mangadex: [0, "Недоступно: лицензия"] },
    details: {
      genres: ["сэйнэн"],
      status: "выпускается",
      author: "Кэнтаро Миура",
      description: "Гатс, наёмник с мечом выше человеческого роста, идёт по следу Гриффита — бывшего друга, который принёс в жертву его отряд ради собственной мечты.",
    },
  },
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
