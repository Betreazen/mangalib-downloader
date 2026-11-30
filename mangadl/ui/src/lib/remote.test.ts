import { describe, expect, it } from "vitest";
import type { ChapterInfo } from "../ipc/types";
import { canonKey, routeOf, selectChapters, syncInvalidates } from "./remote";

const ch = (number: string, volume = "1", branch_id: string | null = "a"): ChapterInfo =>
  ({ chapter_id: `${branch_id}:${volume}-${number}`, volume, number, name: "", branch_id, team: null, paid: false }) as unknown as ChapterInfo;

describe("canonKey", () => {
  it("канонизирует номера как ядро", () => {
    expect(canonKey({ volume: "1", number: "10.0" })).toBe("1-10");
    expect(canonKey({ volume: "1", number: "10.50" })).toBe("1-10.5");
    expect(canonKey({ volume: "", number: "5" })).toBe("-5");
    expect(canonKey({ volume: "1.0", number: "extra" })).toBe("1-extra");
  });
});

describe("selectChapters", () => {
  const list = [ch("1"), ch("2"), ch("2", "1", "b"), ch("3", "1", "b")];

  it("all: уникальные по (том, номер), первая ветка побеждает", () => {
    expect(selectChapters(list, { kind: "all" }).map((c) => c.chapter_id)).toEqual(["a:1-1", "a:1-2", "b:1-3"]);
  });
  it("from: номер не меньше заданного", () => {
    expect(selectChapters(list, { kind: "from", chapter: "2" }).map((c) => c.number)).toEqual(["2", "3"]);
  });
  it("keys: по каноническим ключам, легаси «1-2.0» тоже", () => {
    expect(selectChapters(list, { kind: "keys", keys: ["1-2.0", "1-3"] }).map((c) => c.number)).toEqual(["2", "3"]);
  });
  it("ветка из команды сужает пул", () => {
    expect(selectChapters(list, { kind: "all" }, "b").map((c) => c.chapter_id)).toEqual(["b:1-2", "b:1-3"]);
  });
});

describe("routeOf", () => {
  const dirs = (uid: string) => (uid === "u1" ? "Берсерк" : undefined);
  it("переводит маршруты S4 в адреса экранов", () => {
    expect(routeOf("title:u1", dirs)).toBe("/title?dir=%D0%91%D0%B5%D1%80%D1%81%D0%B5%D1%80%D0%BA");
    expect(routeOf("title:нет", dirs)).toBe("/title?uid=%D0%BD%D0%B5%D1%82");
    expect(routeOf("about", dirs)).toBe("/settings/about");
    expect(routeOf("/title?dir=x", dirs)).toBe("/title?dir=x");
    expect(routeOf(null, dirs)).toBeNull();
    expect(routeOf("чужое", dirs)).toBeNull();
  });
});

describe("syncInvalidates", () => {
  it("синк перечитывает инвентарь и команды, но не устройства (D65)", () => {
    expect(syncInvalidates(["s4", "inventory"])).toBe(true);
    expect(syncInvalidates(["s4", "sent", "u1"])).toBe(true);
    expect(syncInvalidates(["s4", "devices"])).toBe(false);
    expect(syncInvalidates(["library"])).toBe(false);
  });
});
