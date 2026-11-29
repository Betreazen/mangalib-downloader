// Данные фейка (спека S2 § 5.3): тайтлы и цифры из макетов. Время — от `now`,
// поэтому под page.clock скриншоты детерминированы. FAKE_ROOT — признак фейка
// для гейта сборки e2e/no-fake.mjs: в dist/ его быть не должно.
import type * as T from "../types";

export const FAKE_ROOT = "C:\\Users\\kuro\\Downloads\\MangaDL";

const S = 1000;
export const sec = (ms: number) => Math.floor(ms / S);

export const SOURCES: T.SourceMeta[] = [
  ["mangalib", "MangaLib", "https://mangalib.me", false],
  ["remanga", "ReManga", "https://remanga.org", false],
  ["senkuro", "Senkuro", "https://senkuro.com", false],
  ["yaoilib", "YaoiLib / SlashLib", "https://v2.slashlib.me", true],
  ["hentailib", "HentaiLib", "https://hentailib.me", true],
  ["mangadex", "MangaDex", "https://mangadex.org", false],
  ["readmanga", "ReadManga", "https://readmanga.io", false],
  ["comx", "Com-X", "https://com-x.life", false],
  ["mangabuff", "MangaBuff", "https://mangabuff.ru", false],
  ["mangapoisk", "MangaPoisk", "https://mangapoisk.io", false],
  ["inkstory", "InkStory", "https://inkstory.net", false],
  ["webtoons", "Webtoons", "https://www.webtoons.com", false],
  ["mangahub", "MangaHub", "https://mangahub.ru", false],
  ["newmanga", "NewManga", "https://newmanga.org", false],
].map(([id, name, base_url, adult]) => ({
  id: id as string,
  name: name as string,
  base_url: base_url as string,
  lang: id === "mangadex" || id === "webtoons" ? "en" : "ru",
  can_download: true,
  status: "verified",
  notes: "",
  adult: adult as boolean,
}));

/** Тайтл библиотеки фейка: сколько глав на диске, сколько прочитано, прогресс. */
interface LibSeed {
  title: string;
  source: string;
  /** Номера скачанных глав [с, по] и том (для ключей). */
  chapters: [number, number];
  volume?: (n: number) => string;
  read?: number;
  progress?: { chapter: number; page: number; agoMin: number };
  tracked?: boolean;
  adult?: boolean;
}

export const LIBRARY: LibSeed[] = [
  {
    title: "Берсерк",
    source: "mangalib",
    chapters: [1, 372],
    volume: (n) => String(Math.min(42, Math.ceil(n / 9))),
    read: 371,
    progress: { chapter: 372, page: 11, agoMin: 40 },
    tracked: true,
  },
  { title: "Магическая битва", source: "remanga", chapters: [1, 272], read: 270, tracked: true, progress: { chapter: 271, page: 3, agoMin: 60 * 26 } },
  { title: "Дандадан", source: "mangalib", chapters: [1, 170], read: 170, tracked: true, progress: { chapter: 170, page: 18, agoMin: 60 * 50 } },
  { title: "Человек-бензопила", source: "senkuro", chapters: [1, 218], read: 200, tracked: true },
  { title: "Ван-Пис", source: "mangalib", chapters: [1, 1166], read: 1100, tracked: true },
  { title: "Ванпанчмен", source: "remanga", chapters: [1, 40], read: 12 },
  { title: "Монстр", source: "mangalib", chapters: [1, 162], read: 162 },
  // Из импорта v2: состояние есть, глав на этом ПК нет («Не на этом ПК»).
  { title: "Провожающая в последний путь Фрирен", source: "mangalib", chapters: [1, 0], read: 0, tracked: true },
];

/** Скачанные раньше главы, которых сейчас нет на диске (chapter_sources v2):
 * «Докачать недостающее». У Ванпанчмена — 41–54, как «14 гл.» в макете. */
export const LOST: Record<string, [number, number]> = { Ванпанчмен: [41, 54] };

/** Страниц в главе: детерминированно от номера. */
export const pagesOf = (n: number) => 16 + (n % 7);

export function chapterKey(seed: LibSeed, n: number): string {
  return `${seed.volume?.(n) ?? ""}-${n}`;
}

export function chapterDir(seed: LibSeed, n: number): string {
  const v = seed.volume?.(n);
  return v ? `Том ${v} Глава ${n}` : `Глава ${n}`;
}

export function recent(now: number): T.HistoryItem<T.RecentValue>[] {
  const items: [string, string, number][] = [
    ["Поднятие уровня в одиночку", "mangalib", 200],
    ["Ванпанчмен", "remanga", 212],
    ["Провожающая в последний путь Фрирен", "mangalib", 142],
    ["Бродяга", "mangalib", 327],
    ["Монстр", "mangalib", 162],
    ["Синяя тюрьма: Блю Лок", "remanga", 318],
  ];
  return items.map(([title, source_id, chapters], i) => ({
    key: `${source_id}:${title}`,
    value: { title, cover_url: "", source_id, manga_id: title, chapters },
    updated_at: now - (i + 1) * 47 * 60 * S,
  }));
}

export function feed(): T.FeedItem[] {
  return [
    { dir: "Магическая битва", title: "Магическая битва", cover_url: "", source_id: "remanga", chapters_label: "гл. 271–272", status: "downloaded" },
    { dir: "Дандадан", title: "Дандадан", cover_url: "", source_id: "mangalib", chapters_label: "гл. 171–172", status: "pending" },
    { dir: "Человек-бензопила", title: "Человек-бензопила", cover_url: "", source_id: "senkuro", chapters_label: "гл. 219", status: "pending" },
    { dir: "Ван-Пис", title: "Ван-Пис", cover_url: "", source_id: "mangalib", chapters_label: "гл. 1167", status: "notify" },
    { dir: "Бродяга", title: "Бродяга", cover_url: "", source_id: "mangalib", chapters_label: "гл. 328", status: "notify" },
  ];
}

export function inventory(now: number): T.InventoryEntry[] {
  return [
    {
      title_key: "Берсерк",
      device: "телефон",
      platform: "phone",
      this_device: false,
      ranges: [[360, 374]],
      progress: { page: 11, at: now - 9 * 60 * S },
    },
    { title_key: "Бродяга", device: "телефон", platform: "phone", this_device: false, ranges: [[1, 60]] },
  ];
}
