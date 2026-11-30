// Смена папки вывода переносит библиотеку: диалог → прогресс → тост; путь
// меняется только после успеха. Выбор папки подменяется через __fakePick.
import { expect, test, type Page } from "@playwright/test";

const NEW = "E:\\Manga";
const OLD = "C:\\Users\\kuro\\Downloads\\MangaDL";

async function pickNew(page: Page) {
  await page.goto("/?fake=default#/settings/download");
  await expect(page.getByText(OLD, { exact: false }).first()).toBeVisible();
  await page.evaluate((p) => Object.assign(window, { __fakePick: p }), NEW);
  await page.getByRole("button", { name: "Изменить" }).click();
  const dlg = page.getByRole("dialog", { name: "Перенести библиотеку?" });
  await expect(dlg).toBeVisible();
  await expect(dlg.getByText(/Перенести библиотеку \(\d+ тайтл.*\) в/)).toBeVisible();
  return dlg;
}

const calls = (page: Page, cmd: string) => page.evaluate((c) => (window as unknown as { __fakeCalls: Record<string, number> }).__fakeCalls[c] ?? 0, cmd);
const root = (page: Page) => page.evaluate(() => JSON.parse(localStorage.getItem("mangadl.device.v3") ?? "{}").outputRoot as string);

test("«Перенести»: прогресс, тост завершения, путь сменился", async ({ page }) => {
  const dlg = await pickNew(page);
  await dlg.getByRole("button", { name: "Перенести", exact: true }).click();
  await expect(dlg).toBeHidden();
  // Ход виден и в Настройках, и тостом (с любого экрана).
  await expect(page.getByText(`Переношу библиотеку в ${NEW}`)).toBeVisible();
  await expect(page.getByText("Переношу библиотеку…")).toBeVisible();
  await expect(page.getByRole("progressbar", { name: "Перенос библиотеки" }).first()).toBeVisible();
  expect(await root(page)).toBe(OLD);
  await expect(page.getByText(/Библиотека перенесена: \d+ тайтл/)).toBeVisible();
  expect(await root(page)).toBe(NEW);
  await expect(page.getByText(NEW, { exact: false }).first()).toBeVisible();
  expect(await calls(page, "library_move")).toBe(1);
  expect(await calls(page, "notify_show")).toBeGreaterThanOrEqual(1);
});

test("«Только сменить папку»: без переноса", async ({ page }) => {
  const dlg = await pickNew(page);
  await dlg.getByRole("button", { name: /Только сменить папку/ }).click();
  await expect(page.getByText(/старые файлы остались/)).toBeVisible();
  expect(await root(page)).toBe(NEW);
  expect(await calls(page, "library_move")).toBe(0);
});

test("«Отмена»: ничего не меняется", async ({ page }) => {
  const dlg = await pickNew(page);
  await dlg.getByRole("button", { name: "Отмена" }).click();
  await expect(dlg).toBeHidden();
  expect(await root(page)).toBe(OLD);
  expect(await calls(page, "library_move")).toBe(0);
});

test("ошибка переноса: путь остаётся старым, понятное сообщение", async ({ page }) => {
  const dlg = await pickNew(page);
  await page.evaluate(() => Object.assign(window, { __fakeMoveFail: "E:\\Manga\\Library\\x.jpg: нет доступа" }));
  await dlg.getByRole("button", { name: "Перенести", exact: true }).click();
  await expect(page.getByText(/Перенос не удался: .*нет доступа\. Библиотека осталась в прежней папке/)).toBeVisible();
  expect(await root(page)).toBe(OLD);
  await expect(page.getByRole("button", { name: "Изменить" })).toBeEnabled();
});
