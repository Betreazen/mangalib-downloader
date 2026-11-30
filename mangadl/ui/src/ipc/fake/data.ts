// Данные фейка (спека S2 § 5.3): тайтлы и цифры из макетов. Время — от `now`,
// поэтому под page.clock скриншоты детерминированы. FAKE_ROOT — признак фейка
// для гейта сборки e2e/no-fake.mjs: в dist/ его быть не должно.
import type * as T from "../types";
import { vol } from "./catalog";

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

/** Тайтлы аккаунта без папки на этом ПК (S1, D60): читал на телефоне. */
interface NoDirSeed {
  title: string;
  adult?: boolean;
  tracked: boolean;
  progress: { chapter: string; page: number; agoMin: number } | null;
  bookmarks: [string, number, string][];
}
export const noDir = (): NoDirSeed[] => [
  { title: "Бродяга", tracked: true, progress: { chapter: "14-120", page: 4, agoMin: 60 * 30 }, bookmarks: [["14-118", 9, "дуэль"]] },
  { title: "Ходячий замок", tracked: false, progress: null, bookmarks: [] },
];

/** uid тайтла фейка — стабильный по названию. */
export const uidOf = (title: string) => `uid-${title}`;

/** Итоги автоскачки при старте (tracker://auto): скачано / только уведомить. */
export const autoOutcomes = (): T.AutoOutcome[] => [
  { uid: uidOf("Магическая битва"), title: "Магическая битва", action: "download", count: 2 },
  { uid: uidOf("Ван-Пис"), title: "Ван-Пис", action: "notify", count: 1 },
];

/** Ручная проверка из трея нашла, но не докачала (кнопка «Скачать»). */
export const trackReports = (): T.TrackReport[] => [
  { dir: "Дандадан", title: "Дандадан", new_chapters: 2, downloaded: 0, errors: [] },
  { dir: "Человек-бензопила", title: "Человек-бензопила", new_chapters: 1, downloaded: 0, errors: [] },
];

/** phone (`&platform=android`): это устройство — телефон Realme, ПК — одно из других. */
export const devices = (now: number, phone = false): T.DeviceView[] => [
  ...(phone
    ? [{ id: "dev-realme", name: "Realme", platform: "android", app_version: "3.0.0", created_at: now - 86400_000, last_seen: now, current: true, this_device: true, chapters: 372 }]
    : []),
  { id: "dev-pc", name: phone ? "ПК" : "Этот ПК", platform: "windows", app_version: "3.0.0", created_at: now - 90 * 86400_000, last_seen: now, current: !phone, this_device: !phone, chapters: 6120 },
  { id: "dev-laptop", name: "Ноутбук", platform: "windows", app_version: "3.0.0", created_at: now - 60 * 86400_000, last_seen: now - 3 * 3600_000, current: false, this_device: false, chapters: 1830 },
  { id: "dev-phone", name: "Телефон", platform: "android", app_version: "3.0.0", created_at: now - 30 * 86400_000, last_seen: now - 26 * 3600_000, current: false, this_device: false, chapters: 410 },
];

const seg = (device_id: string, from: number, to: number, title = ""): T.InvDetail => ({
  title,
  cover_url: "",
  device_id,
  this_device: false,
  count: to - from + 1,
  label: `гл. ${from}–${to}`,
  segments: [[from, to]],
  keys: Array.from({ length: to - from + 1 }, (_, i) => `${vol(from + i)}-${from + i}`),
});

/** Главы на других устройствах: uid → записи. */
export const inventory = (): Record<string, T.InvDetail[]> => ({
  [uidOf("Берсерк")]: [seg("dev-phone", 360, 374)],
  [uidOf("Провожающая в последний путь Фрирен")]: [seg("dev-phone", 1, 60)],
  // Только на телефоне: папки на ПК нет.
  [uidOf("Бродяга")]: [seg("dev-phone", 1, 60, "Бродяга")],
});
