// Начальное состояние фронта на фейке: идущая скачка + очередь, как на макете
// Главной («Дандадан · гл. 171», «идёт · +2»).
import { downloads } from "../../app/runtime";
import type { ChapterInfo, DownloadReport } from "../types";
import type { Job } from "../../state/downloads";
import { FAKE_ROOT } from "./data";
import { scenario } from "./index";

const ch = (n: number): ChapterInfo => ({ chapter_id: String(n), volume: "", number: String(n), name: "", team: "", branch_id: null });

/** Завершённое задание для «Готово за сессию» (сценарий downloading). */
function done(title: string, sourceId: string, nums: number[], report: Partial<DownloadReport>, origin?: string): Job {
  return {
    id: -nums[0]!, outputRoot: FAKE_ROOT, title, sourceId, mangaId: title, cover: null, adult: null, chapters: nums.map(ch), origin,
    status: "done", progress: null, error: null,
    report: { manga_title: title, chapters_done: 0, chapters_failed: 0, chapters_locked: 0, chapters_unreleased: 0, chapters_skipped: 0, errors: [], output_dir: title, cancelled: false, paused: false, chapters_remaining: 0, ...report },
  };
}

export function seed() {
  if (scenario === "downloading") {
    downloads.store.setState({
      history: [
        done("Магическая битва", "remanga", [271, 272], { chapters_done: 2 }, "трекер · 14:02"),
        done("Берсерк", "remanga", Array.from({ length: 15 }, (_, i) => 360 + i), { chapters_done: 13, chapters_locked: 1, chapters_failed: 1, errors: ["гл. 371: 2 страницы не скачались (таймаут)"] }),
      ],
    });
  }
  if (scenario !== "default" && scenario !== "downloading") return;
  const base = { outputRoot: FAKE_ROOT, cover: null, adult: null };
  downloads.enqueue([
    { ...base, title: "Дандадан", sourceId: "mangalib", mangaId: "dandadan", chapters: [ch(171), ch(172)], origin: "трекер" },
    { ...base, title: "Ванпанчмен", sourceId: "remanga", mangaId: "onepunchman", chapters: [41, 42, 43].map(ch) },
    { ...base, title: "Синяя тюрьма: Блю Лок", sourceId: "remanga", mangaId: "bluelock", chapters: [1, 2].map(ch), origin: "с телефона" },
  ]);
}
