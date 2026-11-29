import AxeBuilder from "@axe-core/playwright";
import { expect, test, type Page } from "@playwright/test";

async function axe(page: Page) {
  const r = await new AxeBuilder({ page }).analyze();
  return r.violations.filter((v) => v.impact === "serious" || v.impact === "critical").map((v) => `${v.id}: ${v.nodes.map((n) => n.target).join(", ")}`);
}

test("новый пользователь: вход → ник → импорт v2 → папка и тема → Главная с туром", async ({ page }) => {
  await page.goto("/?fake=new-user#/");
  await expect(page).toHaveURL(/#\/welcome\/login$/);
  expect(await axe(page)).toEqual([]);
  await page.getByRole("button", { name: /Войти через Google/ }).click();
  await expect(page.getByText("Ждём ответа из браузера…")).toBeVisible();

  await expect(page).toHaveURL(/#\/welcome\/nick$/, { timeout: 5000 });
  // 18+ по умолчанию скрыто (D43).
  await expect(page.getByRole("radio", { name: /Скрывать 18\+/ })).toHaveAttribute("aria-checked", "true");
  const nick = page.getByLabel("Ник");
  await nick.fill("ад");
  await page.getByRole("button", { name: "Дальше" }).click();
  await expect(page.getByText(/3–24 символа/).first()).toBeVisible();
  await nick.fill("admin");
  await page.getByRole("button", { name: "Дальше" }).click();
  await expect(page.getByText("этот ник уже занят")).toBeVisible();
  await nick.fill("kuro");
  await expect(page.getByText("подходит")).toBeVisible();
  expect(await axe(page)).toEqual([]);
  await page.getByRole("button", { name: "Дальше" }).click();

  await expect(page).toHaveURL(/#\/welcome\/import$/);
  await expect(page.getByText("1 318")).toBeVisible();
  expect(await axe(page)).toEqual([]);
  await page.getByRole("button", { name: "Перенести в аккаунт" }).click();

  await expect(page).toHaveURL(/#\/welcome\/setup$/);
  await page.getByRole("radio", { name: /Бумага/ }).click();
  await expect(page.locator("html")).toHaveAttribute("data-theme", "light");
  await expect(page.getByText(/Свободно 412 ГБ/)).toBeVisible();
  await expect(page.getByRole("switch", { name: "Работать в трее" })).toHaveAttribute("data-state", "checked");
  await expect(page.getByRole("switch", { name: "Запускать вместе с Windows" })).toHaveAttribute("data-state", "unchecked");
  expect(await axe(page)).toEqual([]);
  await page.getByRole("button", { name: "Готово" }).click();

  await expect(page.getByRole("heading", { level: 1, name: "Главная" })).toBeVisible();
  const tour = page.getByRole("dialog", { name: /Подсказка 1 из 3/ });
  await expect(tour).toBeVisible();
  await tour.getByRole("button", { name: "Дальше" }).click();
  await page.getByRole("dialog", { name: /Подсказка 2 из 3/ }).getByRole("button", { name: "Дальше" }).click();
  await page.getByRole("dialog", { name: /Подсказка 3 из 3/ }).getByRole("button", { name: "Понятно" }).click();
  await expect(page.getByRole("dialog", { name: /Подсказка/ })).toHaveCount(0);
});

test("аккаунт не допущен", async ({ page }) => {
  await page.goto("/?fake=denied#/");
  await page.getByRole("button", { name: /Войти через Google/ }).click();
  await expect(page.getByRole("alert")).toContainText("Аккаунт не допущен");
});

test("отмена входа возвращает кнопку", async ({ page }) => {
  await page.goto("/?fake=new-user#/welcome/login");
  await page.getByRole("button", { name: /Войти через Google/ }).click();
  await page.getByRole("button", { name: "Отмена" }).click();
  await expect(page.getByRole("button", { name: /Войти через Google/ })).toBeVisible();
});

test("без библиотеки v2 шага импорта нет", async ({ page }) => {
  await page.goto("/?fake=new-user-clean#/welcome/login");
  await page.getByRole("button", { name: /Войти через Google/ }).click();
  await expect(page).toHaveURL(/#\/welcome\/nick$/, { timeout: 5000 });
  await expect(page.getByRole("list", { name: "Шаги" }).getByRole("listitem")).toHaveCount(2);
  await page.getByLabel("Ник").fill("kuro");
  await page.getByRole("button", { name: "Дальше" }).click();
  await expect(page).toHaveURL(/#\/welcome\/setup$/);
});

test("18+: выбор сохраняется в настройках аккаунта", async ({ page }) => {
  await page.goto("/?fake=new-user#/welcome/nick");
  await page.getByRole("radio", { name: /Показывать 18\+/ }).click();
  await expect(page.getByRole("radio", { name: /Показывать 18\+/ })).toHaveAttribute("aria-checked", "true");
  await page.reload();
  await expect(page.getByRole("radio", { name: /Показывать 18\+/ })).toHaveAttribute("aria-checked", "true");
});

test("перезапуск на шаге онбординга при уже заданном нике — на Главную", async ({ page }) => {
  // Окно восстанавливает адрес #/welcome/nick, а ник уже есть (перезапуск / синк).
  await page.goto("/?fake=default#/welcome/nick");
  await expect(page.getByRole("heading", { level: 1, name: "Главная" })).toBeVisible();
});
