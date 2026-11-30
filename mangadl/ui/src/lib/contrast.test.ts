// Контраст токенов обеих тем (спека S2 § 11.2): текст ≥ 4.5:1, рамки и фокус ≥ 3:1.
import { readFileSync } from "node:fs";
import { describe, expect, it } from "vitest";

const css = readFileSync(new URL("../styles/tokens.css", import.meta.url), "utf8");

function theme(selector: string): Record<string, string> {
  const block = css.slice(css.indexOf(selector)).split("}")[0]!;
  return Object.fromEntries([...block.matchAll(/--([\w-]+):\s*(#[0-9a-f]{6})/gi)].map((m) => [m[1], m[2]]));
}

const lum = (hex: string) => {
  const [r, g, b] = [1, 3, 5].map((i) => {
    const c = parseInt(hex.slice(i, i + 2), 16) / 255;
    return c <= 0.03928 ? c / 12.92 : ((c + 0.055) / 1.055) ** 2.4;
  });
  return 0.2126 * r! + 0.7152 * g! + 0.0722 * b!;
};
const ratio = (a: string, b: string) => {
  const [x, y] = [lum(a), lum(b)].sort((p, q) => q - p);
  return (x! + 0.05) / (y! + 0.05);
};

const TEXT: [string, string][] = [
  ["fg", "bg"], ["fg-2", "bg"], ["dim", "bg"], ["dim", "panel"], ["dim", "bg-deep"],
  ["link", "bg"], ["accent-2-fg", "bg"], ["accent-2-fg", "panel"], ["ok", "bg"], ["ok", "panel"],
  ["warn", "bg"], ["crit", "bg"], ["accent-fg", "accent"], ["fg", "panel"], ["fg", "bg-deep"],
];
const UI: [string, string][] = [["rule", "bg"], ["accent-2", "bg"], ["accent", "bg"], ["accent-2", "panel"]];

describe.each([
  ["Тушь", ":root {"],
  ["Бумага", ':root[data-theme="light"]'],
])("контраст: %s", (_, sel) => {
  const t = { ...theme(":root {"), ...theme(sel) };
  it.each(TEXT)("текст %s на %s ≥ 4.5", (fg, bg) => expect(ratio(t[fg]!, t[bg]!)).toBeGreaterThanOrEqual(4.5));
  it.each(UI)("элемент %s на %s ≥ 3", (fg, bg) => expect(ratio(t[fg]!, t[bg]!)).toBeGreaterThanOrEqual(3));
});
