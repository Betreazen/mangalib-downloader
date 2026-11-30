import { describe, expect, it } from "vitest";
import { bestPerSource, chapterName, chapterSources, branches, byVolume, keyOf, missing, parseRange, visibleChapters } from "./chapters";
import type { AggregatedTitle, ChapterInfo } from "../ipc/types";

const ch = (number: string, branch_id: string | null = null, team = "", volume = "1"): ChapterInfo => ({
  chapter_id: `${branch_id}/${number}`, volume, number, name: "", team, branch_id,
});

describe("главы", () => {
  it("авто: уникальные (том, номер), первая встреча побеждает", () => {
    const list = [ch("1", "a", "A"), ch("2", "a", "A"), ch("2", "b", "B"), ch("3", "b", "B")];
    expect(visibleChapters(list, "auto").map((c) => c.chapter_id)).toEqual(["a/1", "a/2", "b/3"]);
    expect(visibleChapters(list, "b").map((c) => c.chapter_id)).toEqual(["b/2", "b/3"]);
  });

  it("ветки: команды, «ветка N», пропуск глав без ветки и команды", () => {
    const list = [ch("1", "a", "Berserk Team"), ch("300", "a", "Berserk Team"), ch("280", "b"), ch("5", null, "")];
    expect(branches(list)).toEqual([
      { id: "a", label: "Berserk Team", range: "гл. 1–300" },
      { id: "b", label: "ветка b", range: "гл. 280–280" },
    ]);
  });

  it("лучший источник: одно издание на сайт, по числу глав", () => {
    const m = (source_id: string, manga_id: string, n: number | null) => ({
      result: { source_id, manga_id, title: "", alt_titles: [], url: "", cover: "", chapters_count: null, extra: null },
      chapters_count: n,
    });
    const t: AggregatedTitle = { key_title: "т", matches: [m("a", "1", 10), m("a", "2", 30), m("b", "3", 20), m("c", "4", null)] };
    expect(bestPerSource(t).map((x) => x.result.manga_id)).toEqual(["2", "3", "4"]);
  });

  it("диапазон: тире, дефис, одно число, обратный порядок, мусор", () => {
    expect(parseRange("360–374")).toEqual([360, 374]);
    expect(parseRange(" 374 - 360 ")).toEqual([360, 374]);
    expect(parseRange("12")).toEqual([12, 12]);
    expect(parseRange("абв")).toBeNull();
  });

  it("недостающие по ключу «том-номер», группы по томам", () => {
    const list = [ch("1"), ch("2"), ch("3", null, "", "2")];
    expect(missing(list, new Set([keyOf(list[0]!)])).map((c) => c.number)).toEqual(["2", "3"]);
    expect(byVolume(list).map((g) => [g.volume, g.chapters.length])).toEqual([["1", 2], ["2", 1]]);
  });
});

it("имя главы из папки", () => {
  expect(chapterName("Том 42 Глава 374 Пламя у ног")).toBe("Пламя у ног");
  expect(chapterName("Глава 12 - Начало")).toBe("Начало");
  expect(chapterName("Том 41 Глава 369")).toBe("Без имени");
});

it("источники глав на ПК: только лежащие на диске, частый — первым", () => {
  const local = [{ key: "1-1" }, { key: "1-2" }, { key: "1-3" }, { key: "1-4" }];
  const sources = { "1-1": "senkuro", "1-2": "mangalib", "1-3": "mangalib", "1-9": "senkuro" };
  expect(chapterSources(local, sources)).toEqual([
    ["mangalib", 2],
    ["senkuro", 1],
    ["", 1],
  ]);
});
