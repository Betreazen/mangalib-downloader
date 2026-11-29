// Разовые скриншоты экрана в обеих темах и узком окне: node e2e/shots.mjs <маршрут> <имя> [сценарий]
// Пишет ui/e2e/out/<имя>-{ink,paper,narrow}.png — для склейки с макетом и отчёта.
import { chromium } from "@playwright/test";
import { mkdirSync } from "node:fs";

const [route = "/", name = "Main", scenario = "default"] = process.argv.slice(2);
const FROZEN = new Date("2026-11-29T18:00:00+03:00");
mkdirSync("e2e/out", { recursive: true });
const browser = await chromium.launch();
for (const [suffix, theme, width] of [["ink", "dark", 1280], ["paper", "light", 1280], ["narrow", "dark", 1000]]) {
  const page = await browser.newPage({ viewport: { width, height: 820 }, reducedMotion: "reduce" });
  await page.clock.install({ time: FROZEN });
  await page.addInitScript((t) => localStorage.setItem("mangadl.device.v3", JSON.stringify({ theme: t })), theme);
  await page.goto(`http://localhost:5173/?fake=${scenario}${theme === "light" ? "&theme=light" : ""}#${route}`);
  await page.clock.runFor(1500);
  await page.waitForTimeout(300);
  await page.screenshot({ path: `e2e/out/${name}-${suffix}.png` });
  await page.close();
}
await browser.close();
console.log("ok");
