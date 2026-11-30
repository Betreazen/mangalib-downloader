// Общая обвязка e2e: замороженное время, сценарий фейка, чистое хранилище.
import { test as base, type Page } from "@playwright/test";

export const FROZEN = new Date("2026-11-29T18:00:00+03:00");

export async function open(page: Page, route = "/", scenario = "default") {
  await page.goto(`/?fake=${scenario}#${route}`);
}

export const test = base.extend<{ page: Page }>({
  page: async ({ page }, use) => {
    await page.clock.install({ time: FROZEN });
    await use(page);
  },
});
export { expect } from "@playwright/test";
