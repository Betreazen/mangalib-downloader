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

  test("пауза посреди задания: глава докачивается, остаток ждёт в начале очереди (D65 п.9)", async ({ page }) => {
    // Фейк качает страницы по таймеру: время стоит и идёт только шагами теста,
    // иначе на загруженной машине глава 171 успевает докачаться до клика.
    const t0 = new Date("2026-11-29T18:00:00+03:00");
    await page.clock.install({ time: t0 });
    await page.clock.pauseAt(new Date(t0.getTime() + 1));
    await page.goto("/?fake=default#/");
    const open = page.getByRole("button", { name: /Загрузки/ }).first();
    while (!(await open.isVisible())) await page.clock.runFor(20);
    await open.click();
    const sheet = page.getByRole("dialog", { name: "Загрузки" });
    await expect(sheet.getByText("глава 1 из 2")).toBeVisible();
    await sheet.getByRole("button", { name: "Пауза" }).click();
    await expect(sheet.getByText("пауза после этой главы")).toBeVisible();
    await page.clock.runFor(10_000);
    await expect(sheet.getByText("Пауза: очередь ждёт.")).toBeVisible();
    await expect(sheet.getByText("пауза · 1 гл. в очереди")).toBeVisible();
    const first = sheet.getByRole("listitem").first();
    await expect(first).toContainText("Дандадан");
    await expect(first).toContainText("гл. 172");
    await sheet.getByRole("button", { name: "Продолжить" }).click();
    await expect(sheet.getByText("глава 1 из 1")).toBeVisible();
  });
});

test.describe("Настройки", () => {
  test("подразделы, смена ника, синхронизация", async ({ page }) => {
    await page.goto("/?fake=default#/");
    await page.getByRole("complementary").getByRole("link", { name: /kuro/ }).click();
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

  for (const scenario of ["default", "logout-locked"]) {
    test(`«Выйти» сразу открывает экран входа, тоста not_signed_in нет (${scenario})`, async ({ page }) => {
      await page.goto(`/?fake=${scenario}#/settings/account`);
      await expect(page.getByRole("button", { name: "Сменить ник" })).toBeVisible();
      await page.getByRole("button", { name: "Выйти", exact: true }).click();
      await expect(page.getByRole("heading", { name: "Войди, чтобы начать" })).toBeVisible();
      await expect(page).toHaveURL(/#\/welcome\/login$/);
      // Фоновые запросы после выхода отвечают not_signed_in — сырой код не всплывает.
      await page.getByRole("button", { name: /Google/ }).first().waitFor();
      await expect(page.getByText("not_signed_in")).toHaveCount(0);
    });
  }

  test("сайты: 18+ прячет HentaiLib/YaoiLib, вход через окно, NewManga", async ({ page }) => {
    await page.goto("/?fake=default#/settings/sites");
    await expect(page.getByText("HentaiLib", { exact: true })).toHaveCount(0);
    await page.getByRole("switch", { name: "Показывать 18+" }).click();
    await expect(page.getByText("HentaiLib", { exact: true }).first()).toBeVisible();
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

test("О программе: проверка и установка обновления (S4)", async ({ page }) => {
  await page.goto("/?fake=default#/settings/about");
  await expect(page.getByText(/MangaDL 3\.0\.0/)).toBeVisible();
  await expect(page.getByText(/последняя/)).toBeVisible();
  await page.getByRole("button", { name: "Проверить обновления" }).click();
  await expect(page.getByText(/доступна 3\.0\.1/)).toBeVisible();
  await page.getByRole("button", { name: "Обновить до 3.0.1" }).click();
  await expect(page.getByRole("button", { name: /Скачиваю \d+%/ })).toBeVisible();
});

test("трей и автозапуск в настройках пишут в S4", async ({ page }) => {
  await page.goto("/?fake=default#/settings/download");
  const auto = page.getByRole("switch", { name: "Запускать вместе с Windows" });
  await expect(auto).toHaveAttribute("data-state", "unchecked");
  await auto.click();
  await expect(auto).toHaveAttribute("data-state", "checked");
});

test("S1: «общий» вход с «Войти своим», маска email, ник проверяется на лету", async ({ page }) => {
  await page.goto("/?fake=default#/settings/sites");
  await page.getByRole("switch", { name: "Показывать 18+" }).click();
  await expect(page.getByText("общий").first()).toBeVisible();
  await expect(page.getByRole("button", { name: "Войти своим" }).first()).toBeVisible();
  await page.goto("/?fake=default#/settings/account");
  await expect(page.getByText("вход через Google · k***@gmail.com")).toBeVisible();
  await page.goto("/?fake=new-user#/welcome/nick");
  await page.getByLabel("Ник").fill("admin");
  await expect(page.getByText(/этот ник уже занят/)).toBeVisible();
  await page.getByLabel("Ник").fill("kuro");
  await expect(page.getByText(/свободен/)).toBeVisible();
});

test.describe("Удалённые команды (S4)", () => {
  test("команда с телефона: в очередь с подписью, итог уходит отправителю", async ({ page }) => {
    await page.goto("/?fake=remote#/");
    await page.getByRole("button", { name: /Загрузки/ }).first().click();
    const sheet = page.getByRole("dialog", { name: "Загрузки" });
    await expect(sheet.getByText("с телефона")).toBeVisible();
    await expect
      .poll(() => page.evaluate(() => (window as unknown as { __fakeReports: Record<string, unknown> }).__fakeReports["in-1"]), { timeout: 20_000 })
      .toEqual({ state: "done", done: 1, failed: 0, locked: 0 });
  });
});
