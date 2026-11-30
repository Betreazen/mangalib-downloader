import AxeBuilder from "@axe-core/playwright";
import { expect, open, test } from "./fixtures";

test.describe("Главная", () => {
  test("показывает три блока по макету", async ({ page }) => {
    await open(page);
    await expect(page.getByRole("heading", { level: 1, name: "Главная" })).toBeVisible();
    const hero = page.getByRole("article");
    await expect(hero.getByRole("heading", { name: "Берсерк" })).toBeVisible();
    await expect(hero.getByText("на ПК гл. 1–372")).toBeVisible();
    await expect(hero.getByText("на телефоне гл. 360–374")).toBeVisible();
    await expect(page.getByText("трекер · проверено 14 мин назад")).toBeVisible();
    await expect(page.getByText("качается 1/2")).toBeVisible();
    await expect(page.getByRole("heading", { name: "Недавно смотрел" })).toBeVisible();
    // Итоги автоскачки S4 (tracker://auto): скачано и «только уведомить».
    await expect(page.getByText("скачано", { exact: true })).toBeVisible();
    await expect(page.getByText("только уведомить")).toBeVisible();
  });

  test("«Продолжить» ведёт в читалку на сохранённую страницу", async ({ page }) => {
    await open(page);
    await page.getByRole("button", { name: "Продолжить" }).click();
    await expect(page).toHaveURL(/#\/read\?dir=%D0%91.*&p=11$/);
  });

  test("«Скачать» у новой главы ставит её в очередь", async ({ page }) => {
    await open(page);
    const row = page.locator("div", { hasText: /^Человек-бензопила/ }).last();
    await page.getByRole("button", { name: "Скачать", exact: true }).click();
    await expect(page.getByText("в очереди")).toBeVisible();
    await expect(row).toBeVisible();
  });

  test("пустая библиотека — подсказка вместо героя", async ({ page }) => {
    await open(page, "/", "empty");
    await expect(page.getByText(/Пока нечего продолжать/)).toBeVisible();
    await expect(page.getByText("Новых глав нет")).toBeVisible();
  });

  test("без входа уводит в онбординг", async ({ page }) => {
    await open(page, "/", "new-user");
    await expect(page).toHaveURL(/#\/welcome\/login/);
  });

  for (const theme of ["dark", "light"]) {
    test(`доступность (${theme})`, async ({ page }) => {
      await page.goto(`/?fake=default&theme=${theme}#/`);
      await expect(page.getByRole("heading", { name: "Главная" })).toBeVisible();
      await expect(page.locator("html")).toHaveAttribute("data-theme", theme);
      // Ждём пересчёта стилей после смены темы, иначе axe читает цвета на полпути.
      const fg = theme === "light" ? "rgb(15, 16, 22)" : "rgb(233, 234, 240)";
      await expect.poll(() => page.locator("h1").evaluate((e) => getComputedStyle(e).color)).toBe(fg);
      const r = await new AxeBuilder({ page }).analyze();
      const bad = r.violations.filter((v) => v.impact === "serious" || v.impact === "critical");
      expect(bad.map((v) => `${v.id}: ${v.nodes.map((n) => n.target).join(", ")}`)).toEqual([]);
    });
  }
});

test.describe("Каркас", () => {
  test("Ctrl K: поиск тайтла и переход", async ({ page }) => {
    await open(page);
    // Библиотека загружена (подпись «на ПК» берётся из неё) — тайтлы есть в палитре.
    await expect(page.getByText("на ПК 40 / 212")).toBeVisible();
    await page.keyboard.press("Control+KeyK");
    const dialog = page.getByRole("dialog");
    await dialog.getByRole("combobox").fill("монст");
    await expect(dialog.getByRole("option", { name: /^Монстр/ })).toBeVisible();
    await page.keyboard.press("Enter");
    await expect(page).toHaveURL(/#\/title\?dir=%D0%9C/);
  });

  test("Ctrl K: «Искать на всех сайтах»", async ({ page }) => {
    await open(page);
    await expect(page.getByRole("heading", { name: "Главная" })).toBeVisible();
    await page.keyboard.press("Control+KeyK");
    await page.getByRole("dialog").getByRole("combobox").fill("ванпанчмен 2");
    await page.getByRole("option", { name: /Искать «ванпанчмен 2»/ }).click();
    await expect(page).toHaveURL(/#\/search\?q=/);
  });

  test("перезапуск сохраняет тему и папку", async ({ page }) => {
    await open(page);
    await expect(page.getByRole("heading", { name: "Главная" })).toBeVisible();
    // Папку кладём «прошлым запуском»: до старта приложения и один раз (живое
    // приложение могло бы перезаписать localStorage своим состоянием).
    await page.addInitScript(() => {
      if (sessionStorage.getItem("seeded")) return;
      sessionStorage.setItem("seeded", "1");
      localStorage.setItem("mangadl.device.v3", JSON.stringify({ outputRoot: "D:/Манга", theme: "dark" }));
    });
    await page.reload();
    await expect(page.getByRole("heading", { name: "Главная" })).toBeVisible();
    await page.keyboard.press("Control+KeyK");
    await page.getByRole("option", { name: /Тема: «Бумага»/ }).click();
    await expect(page.locator("html")).toHaveAttribute("data-theme", "light");
    await page.reload();
    await expect(page.locator("html")).toHaveAttribute("data-theme", "light");
    await expect(page.getByRole("heading", { name: "Главная" })).toBeVisible();
    // Настройки читаются до первой записи: дефолты не затёрли сохранённое (баг v2, ca136cf).
    const d = await page.evaluate(() => JSON.parse(localStorage.getItem("mangadl.device.v3")!));
    expect(d).toMatchObject({ outputRoot: "D:/Манга", theme: "light" });
  });

  test("узкое окно: рейка иконок, разделы доступны по имени", async ({ page }) => {
    await page.setViewportSize({ width: 1000, height: 800 });
    await open(page);
    const nav = page.getByRole("navigation", { name: "Разделы" });
    await expect(nav.getByRole("link", { name: "Топ-100" })).toBeVisible();
    await expect(page.locator("aside")).toHaveCSS("width", "64px");
    await nav.getByRole("link", { name: "Топ-100" }).click();
    await expect(page).toHaveURL(/#\/top$/);
  });
});

test.describe("Снимки", () => {
  for (const [name, theme, width] of [["ink", "dark", 1280], ["paper", "light", 1280], ["narrow", "dark", 1000]] as const) {
    test(`Главная · ${name}`, async ({ page }) => {
      await page.setViewportSize({ width, height: 820 });
      await page.goto(`/?fake=default&still&theme=${theme}#/`);
      await expect(page.getByText("качается 1/2")).toBeVisible();
      // Эталон — только готовый экран: герой загружен, а не «Смотрю библиотеку…».
      await expect(page.getByRole("article").getByText("том 42 · глава 372 · стр. 12 / 17")).toBeVisible();
      await expect(page.getByRole("article").getByText("на телефоне гл. 360–374")).toBeVisible();
      // Лента собирается в два шага (отчёты трекера, затем tracker://auto). Анимации
      // появления (.rise) должны закончиться сами: если их доматывает Playwright,
      // композитные слои другие и ряд «Недавно смотрел» съезжает на 1 px.
      await expect(page.getByText("только уведомить")).toBeVisible();
      await page.evaluate(() => document.fonts.ready);
      await page.waitForFunction(() => document.getAnimations().every((a) => a.playState !== "running"));
      await expect(page).toHaveScreenshot(`main-${name}.png`, { mask: [page.locator("aside [role=progressbar]"), page.getByText(/^стр\. \d+ \/ \d+$/)] });
    });
  }
});

test("адрес без ведущего «/» не даёт пустой экран — редирект на Главную", async ({ page }) => {
  await page.goto("/?fake=default#C:/Program Files/Git/");
  await expect(page.getByRole("heading", { level: 1, name: "Главная" })).toBeVisible();
});
