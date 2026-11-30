import { expect, it } from "vitest";
import { place, scaleOf, toRanges } from "./InventoryStrip";

it("номера глав → сплошные отрезки", () => {
  expect(toRanges([3, 1, 2, 7, 8, 8, 10.5])).toEqual([[1, 3], [7, 8], [10, 10]]);
  expect(toRanges([])).toEqual([]);
});

it("глава 0 и дробные (0.1, 0.2, 40.5) ложатся в целые ячейки и не рвут отрезок", () => {
  expect(toRanges([0.1, 0.2, 1, 2, 39, 40, 40.5, 41])).toEqual([[0, 2], [39, 41]]);
});

it("шкала: от min(1, наименьшей главы) до max(всего, наибольшей)", () => {
  expect(scaleOf([[[1, 115]]], 1217)).toEqual({ lo: 1, hi: 1217 });
  expect(scaleOf([[[0, 12]], [[0, 115], [1190, 1200]]], 1217)).toEqual({ lo: 0, hi: 1217 });
  expect(scaleOf([[[50, 60]]], 0)).toEqual({ lo: 1, hi: 60 }); // число глав неизвестно
  expect(scaleOf([[]], 0)).toEqual({ lo: 1, hi: 1 }); // пусто — без деления на 0
});

it("отрезки «0-12», «0-115», «1190-1200» из 1217 ложатся пропорционально", () => {
  const s = scaleOf([[[0, 12], [0, 115], [1190, 1200]]], 1217); // 0..1217 — 1218 ячеек
  const pct = (n: number) => (n / 1218) * 100;
  const close = (a: { left: number; width: number }, left: number, width: number) => {
    expect(a.left).toBeCloseTo(left, 6);
    expect(a.width).toBeCloseTo(width, 6);
  };
  close(place([0, 12], s), 0, pct(13));
  close(place([0, 115], s), 0, pct(116));
  close(place([1190, 1200], s), pct(1190), pct(11));
  // Правый край последней главы — ровно 100%.
  const last = place([1217, 1217], s);
  expect(last.left + last.width).toBeCloseTo(100, 6);
});

it("шкала от 1: глава 1 у левого края, за краями отрезок обрезается", () => {
  const s = { lo: 1, hi: 100 };
  expect(place([1, 50], s)).toEqual({ left: 0, width: 50 });
  expect(place([-5, 10], s)).toEqual({ left: 0, width: 10 });
  expect(place([90, 150], s)).toEqual({ left: 89, width: 11 });
  expect(place([200, 210], s).width).toBe(0);
});
