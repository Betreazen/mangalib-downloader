import { expect, it } from "vitest";
import { missingKeys, needsRestore } from "./restore";
import type { LibraryTitleDetail } from "../ipc/types";

const detail = (have: string[], sources: string[], srcs: Record<string, string> = { mangalib: "x" }): LibraryTitleDetail => ({
  meta: { version: 1, title: "T", norm_title: "t", sources: srcs, cover_url: "", chapter_sources: Object.fromEntries(sources.map((k) => [k, "mangalib"])) },
  state: { version: 1, tracked: null, progress: null, read: {}, bookmarks: {}, reader: null },
  chapters: have.map((key) => ({ dir: key, key, volume: "", number: key.slice(1), pages: 1, bytes: 1 })),
});

it("недостающие = были в chapter_sources, нет на диске", () => {
  expect(missingKeys(detail(["-1"], ["-1", "-2", "-3"]))).toEqual(["-2", "-3"]);
  expect(needsRestore(detail(["-1"], ["-1"]))).toBe(false);
});
it("после импорта v2: глав нет, источники есть — тоже нужен план", () => {
  expect(needsRestore(detail([], []))).toBe(true);
  expect(needsRestore(detail([], [], {}))).toBe(false);
});
