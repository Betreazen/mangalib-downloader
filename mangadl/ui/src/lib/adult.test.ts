import { describe, expect, it } from "vitest";
import { searchSources, visible } from "./adult";
import type { SourceMeta } from "../ipc/types";

describe("фильтр 18+", () => {
  const items = [{ t: "a", adult: true }, { t: "b", adult: false }, { t: "c" }, { t: "d", adult: null }];
  it("скрывает только явное 18+, неизвестное показывает", () => {
    expect(visible(items, false).map((i) => i.t)).toEqual(["b", "c", "d"]);
    expect(visible(items, true)).toHaveLength(4);
  });
  it("не опрашивает сайты целиком 18+", () => {
    const src = [{ id: "mangalib", adult: false }, { id: "hentailib", adult: true }] as SourceMeta[];
    expect(searchSources(src, false)).toEqual(["mangalib"]);
    expect(searchSources(src, true)).toBeNull(); // null = все сайты
  });
});
