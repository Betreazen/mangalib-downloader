import { describe, expect, it } from "vitest";
import { ago, range, size, votes } from "./format";

describe("форматтеры", () => {
  it("ago", () => {
    const now = 10_000_000_000;
    expect(ago(now - 20_000, now)).toBe("только что");
    expect(ago(now - 14 * 60_000, now)).toBe("14 мин назад");
    expect(ago(now - 3 * 3_600_000, now)).toBe("3 ч назад");
    expect(ago(now - 50 * 3_600_000, now)).toBe("2 дн назад");
  });
  it("votes как в v2", () => {
    expect(votes(950)).toBe("950");
    expect(votes(12_345)).toBe("12.3k");
    expect(votes(22_000)).toBe("22k"); // без «.0», как в макете Top
    expect(votes(123_456)).toBe("123k");
  });
  it("size", () => {
    expect(size(10.2 * 1024 ** 3)).toBe("10 ГБ");
    expect(size(1.5 * 1024 ** 3)).toBe("1.5 ГБ");
    expect(size(340 * 1024 ** 2)).toBe("340 МБ");
    expect(size(1024 ** 2)).toBe("1 МБ");
    expect(size(500)).toBe("500 Б");
  });
  it("range", () => {
    expect(range(1, 374)).toBe("1–374");
    expect(range(219, 219)).toBe("219");
  });
});

import { plural } from "./format";
describe("plural", () => {
  const w: [string, string, string] = ["тайтл", "тайтла", "тайтлов"];
  it.each([[1, "1 тайтл"], [3, "3 тайтла"], [5, "5 тайтлов"], [11, "11 тайтлов"], [21, "21 тайтл"], [112, "112 тайтлов"], [22, "22 тайтла"]])(
    "%i", (n, s) => expect(plural(n as number, w)).toBe(s),
  );
});
