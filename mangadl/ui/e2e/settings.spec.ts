// Настройки: синк без стопки тостов, ник ≤ 24, метки входов на сайты (D65).
import { expect, test, type Page } from "@playwright/test";

const calls = (page: Page, cmd: string) => page.evaluate((c) => (window as unknown as { __fakeCalls: Record<string, number> }).__fakeCalls[c] ?? 0, cmd);

test("фоновый sync://done не даёт тостов; ручной синк — ровно один", async ({ page }) => {
  await page.goto("/?fake=default#/settings/account");
  await expect(page.getByRole("button", { name: "Синхронизировать сейчас" })).toBeVisible();
  // Фоновый синк (D16) шлёт событие сам — как бэкенд раз в 2 мин/по фокусу.
  for (let i = 0; i < 3; i++) {
    await page.evaluate(() => (window as unknown as { __fakeEmit: (e: string, p: unknown) => void }).__fakeEmit("sync://done", { pulled: 0, pushed: 0, error: null }));
  }
  await page.waitForTimeout(3000);
  await expect(page.getByText(/Синхронизировано:/)).toHaveCount(0);
  expect(await calls(page, "sync_now")).toBe(0);

  await page.getByRole("button", { name: "Синхронизировать сейчас" }).click();
  await expect(page.getByText(/Синхронизировано:/)).toHaveCount(1);
  await page.waitForTimeout(1500);
  await expect(page.getByText(/Синхронизировано:/)).toHaveCount(1);
  expect(await calls(page, "sync_now")).toBe(1);
});

test("поле смены ника не длиннее 24 символов", async ({ page }) => {
  await page.goto("/?fake=default#/settings/account");
  await page.getByRole("button", { name: "Сменить ник" }).click();
  const input = page.getByRole("textbox", { name: "Новый ник" });
  await input.fill("");
  await input.pressSequentially("BetreazenBetreazenBetreazen");
  await expect(input).toHaveValue("BetreazenBetreazenBetrea");
});

test("входы на сайты: метки состояния, «вход не нужен», проверка", async ({ page }) => {
  await page.goto("/?fake=default#/settings/sites");
  await expect(page.getByText("вход действует")).toBeVisible();
  await expect(page.getByText("вход истёк")).toBeVisible();
  await expect(page.getByRole("button", { name: "Войти заново" })).toBeVisible();
  await expect(page.getByText(/Senkuro.*— вход не нужен/)).toBeVisible();
  await page.getByRole("button", { name: "Проверить входы" }).click();
  await expect(page.getByText(/проверено только что/)).toBeVisible();
});
