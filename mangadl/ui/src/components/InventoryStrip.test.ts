import { expect, it } from "vitest";
import { toRanges } from "./InventoryStrip";

it("номера глав → сплошные отрезки", () => {
  expect(toRanges([3, 1, 2, 7, 8, 8, 10.5])).toEqual([[1, 3], [7, 8], [10, 10]]);
  expect(toRanges([])).toEqual([]);
});
