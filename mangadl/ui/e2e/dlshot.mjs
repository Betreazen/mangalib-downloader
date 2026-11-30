// Снимок панели загрузок: открыть мини-панель сайдбара, дождаться итогов.
import { chromium } from "@playwright/test";
const b = await chromium.launch();
for (const [suffix, theme] of [["ink", "dark"], ["paper", "light"]]) {
  const p = await b.newPage({ viewport: { width: 1280, height: 820 }, reducedMotion: "reduce" });
  await p.clock.setFixedTime(new Date("2026-11-29T18:00:00+03:00"));
  await p.goto(`http://localhost:5173/?fake=downloading&still${theme === "light" ? "&theme=light" : ""}#/`);
  await p.getByRole("button", { name: /Загрузки/ }).first().click();
  await p.waitForTimeout(1500);
  await p.screenshot({ path: `e2e/out/Downloads-${suffix}.png` });
  await p.close();
}
await b.close();
