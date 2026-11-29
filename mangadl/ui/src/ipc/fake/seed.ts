// Начальное состояние фронта на фейке: идущая скачка + очередь, как на макете
// Главной («Дандадан · гл. 171», «идёт · +2»).
import { downloads } from "../../app/runtime";
import type { ChapterInfo } from "../types";
import { FAKE_ROOT } from "./data";
import { scenario } from "./index";

const ch = (n: number): ChapterInfo => ({ chapter_id: String(n), volume: "", number: String(n), name: "", team: "", branch_id: null });

export function seed() {
  if (scenario !== "default") return;
  const base = { outputRoot: FAKE_ROOT, cover: null, adult: null };
  downloads.enqueue([
    { ...base, title: "Дандадан", sourceId: "mangalib", mangaId: "dandadan", chapters: [ch(171), ch(172)], origin: "трекер" },
    { ...base, title: "Ванпанчмен", sourceId: "remanga", mangaId: "onepunchman", chapters: [41, 42, 43].map(ch) },
    { ...base, title: "Синяя тюрьма: Блю Лок", sourceId: "remanga", mangaId: "bluelock", chapters: [1, 2].map(ch), origin: "с телефона" },
  ]);
}
