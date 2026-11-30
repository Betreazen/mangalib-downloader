// Склейка «макет | приложение» (спека S2 § 11.3): node e2e/compare.mjs <Макет> [вариант]
// Макет — docs/v3/mockups/<Макет>.dc.html в 1280×820 (рантайм холста не нужен:
// разметка и стили внутри файла). Приложение — e2e/out/<Макет>-<вариант>.png
// из shots.mjs. Результат — e2e/out/compare/<Макет>-<вариант>.png.
import { chromium } from "@playwright/test";
import { mkdirSync, readFileSync } from "node:fs";
import { resolve } from "node:path";
import { pathToFileURL } from "node:url";

const [name = "Main", variant = "ink"] = process.argv.slice(2);
const mock = resolve("../../docs/v3/mockups", `${name}.dc.html`);
mkdirSync("e2e/out/compare", { recursive: true });

const browser = await chromium.launch();
const page = await browser.newPage({ viewport: { width: 1280, height: 820 } });
await page.goto(pathToFileURL(mock).href);
await page.waitForLoadState("networkidle");
const mockPng = await page.screenshot();
const appPng = readFileSync(`e2e/out/${name}-${variant}.png`);
const b64 = (b) => `data:image/png;base64,${b.toString("base64")}`;
await page.setViewportSize({ width: 2580, height: 860 });
await page.setContent(`<body style="margin:0;background:#444;display:flex;gap:20px;font:14px sans-serif;color:#fff">
  <figure style="margin:0"><figcaption>макет ${name}</figcaption><img src="${b64(mockPng)}"></figure>
  <figure style="margin:0"><figcaption>приложение · ${variant}</figcaption><img src="${b64(appPng)}"></figure></body>`);
await page.screenshot({ path: `e2e/out/compare/${name}-${variant}.png`, fullPage: true });
await browser.close();
console.log(`e2e/out/compare/${name}-${variant}.png`);
