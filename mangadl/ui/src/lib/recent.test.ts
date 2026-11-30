import { describe, expect, it } from "vitest";
import { dedupeRecent } from "./recent";
import type { HistoryItem, RecentValue } from "../ipc/types";

const rec = (source_id: string, manga_id: string, title: string, updated_at: number): HistoryItem<RecentValue> => ({
  key: `${source_id}:${manga_id}`,
  value: { title, cover_url: "", source_id, manga_id },
  updated_at,
});

describe("«Недавно смотрел»: склейка дублей", () => {
  it("один тайтл с разных источников — одна карточка, самая свежая; старые ключи к удалению", () => {
    const known = [{ id: "u-op", title: "Ван Пис", sources: { mangalib: "op", remanga: "one-piece" } }];
    const { list, stale } = dedupeRecent(
      [rec("mangalib", "op", "Ван Пис", 1), rec("remanga", "one-piece", "Ван Пис", 3), rec("senkuro", "x", "Берсерк", 2)],
      known,
    );
    expect(list.map((h) => h.key)).toEqual(["remanga:one-piece", "senkuro:x"]);
    expect(stale).toEqual(["mangalib:op"]);
  });

  it("источника нет в sources — известный тайтл находится по названию", () => {
    const known = [{ id: "u-kf", title: "Монолог фармацевта", sources: { mangalib: "kf" } }];
    const { list, stale } = dedupeRecent(
      [rec("mangalib", "kf", "Монолог фармацевта", 3), rec("remanga", "kf2", "монолог фармацевта ", 2), rec("senkuro", "kf3", "Монолог фармацевта", 1)],
      known,
    );
    expect(list).toHaveLength(1);
    expect(stale).toEqual(["remanga:kf2", "senkuro:kf3"]);
  });

  it("незнакомый тайтл склеивается по названию, но записи не удаляются", () => {
    const { list, stale } = dedupeRecent([rec("a", "1", "Фрирен", 2), rec("b", "2", "Фрирен", 1)], []);
    expect(list.map((h) => h.key)).toEqual(["a:1"]);
    expect(stale).toEqual([]);
  });
});
