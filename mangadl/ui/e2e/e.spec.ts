import AxeBuilder from "@axe-core/playwright";
import { expect, test, type Page } from "@playwright/test";

async function axe(page: Page) {
  const r = await new AxeBuilder({ page }).analyze();
  return r.violations.filter((v) => v.impact === "serious" || v.impact === "critical").map((v) => `${v.id}: ${v.nodes.map((n) => n.target).join(", ")}`);
}

test.describe("Загрузки", () => {
  test("панель: сейчас, очередь, перестановка, удаление, пауза, отмена", async ({ page }) => {
    await page.goto("/?fake=default#/");
    await page.getByRole("button", { name: /Загрузки/ }).first().click();
    const sheet = page.getByRole("dialog", { name: "Загрузки" });
    await expect(sheet.getByText("Сейчас")).toBeVisible();
    await expect(sheet.getByText("с телефона")).toBeVisible();
    const items = sheet.getByRole("listitem");
    await expect(items.first()).toContainText("Ванпанчмен");
    // Перетаскивание: второе задание наверх.
    const h = await items.nth(1).boundingBox();
    const t = await items.first().boundingBox();
    await page.mouse.move(h!.x + 20, h!.y + h!.height / 2);
    await page.mouse.down();
    await page.mouse.move(t!.x + 20, t!.y + 2, { steps: 12 });
    await page.mouse.up();
    await expect(items.first()).toContainText("Синяя тюрьма");
    await sheet.getByRole("button", { name: "Убрать «Ванпанчмен» из очереди" }).click();
    await expect(sheet.getByText("Ванпанчмен")).toHaveCount(0);
    await sheet.getByRole("button", { name: "Пауза" }).click();
    await expect(sheet.getByRole("button", { name: "Продолжить" })).toHaveAttribute("aria-pressed", "true");
    await sheet.getByRole("button", { name: "Отменить" }).click();
    await expect(sheet.getByText("остановлено")).toBeVisible({ timeout: 5000 });
    await expect(sheet.getByText("Пауза: очередь ждёт.")).toBeVisible();
    expect(await axe(page)).toEqual([]);
  });
});

test.describe("Настройки", () => {
  test("подразделы, смена ника, синхронизация", async ({ page }) => {
    await page.goto("/?fake=default#/");
    await page.getByRole("link", { name: /kuro/ }).click();
    await expect(page).toHaveURL(/#\/settings\/account$/);
    await page.getByRole("button", { name: "Сменить ник" }).click();
    await page.getByLabel("Новый ник").fill("kuro_2");
    await page.getByRole("button", { name: "Сохранить" }).click();
    await expect(page.getByRole("complementary").getByText("kuro_2")).toBeVisible();
    await page.getByRole("button", { name: "Синхронизировать сейчас" }).click();
    await expect(page.getByText(/Синхронизировано: получено 2/)).toBeVisible();
    expect(await axe(page)).toEqual([]);
  });

  test("выход без сети: предупреждение о несинхронизированном", async ({ page }) => {
    await page.goto("/?fake=offline#/settings/account");
    await page.getByRole("button", { name: "Выйти", exact: true }).click();
    const dlg = page.getByRole("dialog", { name: "Нет связи с сервером" });
    await expect(dlg).toContainText("3 несинхронизированных изменений");
    await dlg.getByRole("button", { name: "Всё равно выйти" }).click();
    await expect(page).toHaveURL(/#\/welcome\/login$/);
  });

  test("сайты: 18+ прячет HentaiLib/YaoiLib, вход через окно, NewManga", async ({ page }) => {
    await page.goto("/?fake=default#/settings/sites");
    await expect(page.getByText("HentaiLib")).toHaveCount(0);
    await page.getByRole("switch", { name: "Показывать 18+" }).click();
    await expect(page.getByText("HentaiLib").first()).toBeVisible();
    const row = page.locator("div", { has: page.getByText("ReadManga", { exact: true }) }).last();
    await row.getByRole("button", { name: "Войти", exact: true }).click();
    await expect(page.getByText("ReadManga: вход сохранён")).toBeVisible();
    await page.getByLabel("Логин NewManga").fill("kuro");
    await page.getByLabel("Пароль NewManga").fill("secret");
    await page.getByRole("button", { name: "Сохранить" }).first().click();
    await expect(page.getByLabel("Логин NewManga")).toHaveCount(0);
    expect(await axe(page)).toEqual([]);
  });

  test("скачивание: папка со свободным местом, CBZ, часы трекера", async ({ page }) => {
    await page.goto("/?fake=default#/settings/download");
    await expect(page.getByText(/свободно 412 ГБ/)).toBeVisible();
    const cbz = page.getByRole("switch", { name: "Собирать CBZ" });
    await cbz.click();
    await expect(cbz).toHaveAttribute("data-state", "checked");
    await page.getByLabel("Часы между проверками").fill("12");
    await page.reload();
    await expect(page.getByRole("switch", { name: "Собирать CBZ" })).toHaveAttribute("data-state", "checked");
    await expect(page.getByLabel("Часы между проверками")).toHaveValue("12");
  });
});

test("QA-панель: Ctrl+Shift+D и doctor", async ({ page }) => {
  await page.goto("/?fake=default#/");
  await expect(page.getByRole("heading", { name: "Главная" })).toBeVisible();
  await page.keyboard.press("Control+Shift+KeyD");
  await expect(page).toHaveURL(/#\/qa$/);
  await page.getByRole("button", { name: "Здоровье источников" }).click();
  await page.getByRole("button", { name: /Перепроверить все/ }).click();
  await expect(page.getByText("403 за Cloudflare")).toBeVisible();
  await page.getByRole("button", { name: "Per-site тест" }).click();
  await page.getByRole("button", { name: "Search only" }).click();
  await expect(page.getByText("3 тайтла")).toBeVisible();
});
