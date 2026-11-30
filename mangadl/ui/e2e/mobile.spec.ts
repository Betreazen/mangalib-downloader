// Экраны S2 на телефоне (≤ 700 px, isMobile + hasTouch, фейк `&platform=android` —
// bootstrap.desktop = false): нет горизонтального переполнения, кнопка
// «Читать/Продолжить» на тайтле и в «Моё», подписи «Этот телефон», компактные
// кнопки. Снимки для отчёта — при SHOTS=<папка>.
import { expect, test, type Locator, type Page } from "@playwright/test";
import { FROZEN } from "./fixtures";

const SHOTS = process.env.SHOTS;
const B = encodeURIComponent("Берсерк");
const PHONE = "/?fake=default&platform=android";

const SCREENS: [string, string][] = [
  ["main", "/"],
  ["search", `/search?q=${encodeURIComponent("берсерк")}`],
  ["top", "/top"],
  ["title", `/title?dir=${B}`],
  ["title-more", `/title?dir=${B}&more=1`],
  ["title-uid", `/title?uid=${encodeURIComponent("uid-Бродяга")}`],
  ["mine", "/mine"],
];

/**
 * Ничего в контенте не вылезает за край: ни прокрутки страницы, ни элементов
 * правее экрана. Не считаются sr-only и то, что обрезано родителем
 * (подпись-заглушка обложки внутри overflow: hidden).
 */
async function noOverflow(page: Page) {
  const r = await page.evaluate(() => {
    const clipped = (el: Element) => {
      for (let p = el.parentElement; p && p !== document.body; p = p.parentElement) {
        if (p.classList.contains("sr-only")) return true;
        const b = p.getBoundingClientRect();
        if (getComputedStyle(p).overflowX !== "visible" && b.right <= innerWidth + 0.5 && b.left >= -0.5) return true;
      }
      return false;
    };
    const out = [...document.querySelectorAll("main *")]
      .filter((el) => {
        const b = el.getBoundingClientRect();
        return b.width > 0 && (b.right > innerWidth + 0.5 || b.left < -0.5) && !el.classList.contains("sr-only") && !clipped(el);
      })
      .map((el) => `${el.tagName.toLowerCase()}.${String(el.className).slice(0, 50)}`);
    return { scroll: document.documentElement.scrollWidth, client: document.documentElement.clientWidth, out };
  });
  expect(r.out).toEqual([]);
  expect(r.scroll).toBeLessThanOrEqual(r.client);
}

/** Тач-цель: не меньше 44 px и не «огромная» (≤ 52). */
async function touchSize(l: Locator) {
  const b = (await l.boundingBox())!;
  expect(b.height).toBeGreaterThanOrEqual(43.5);
  expect(b.height).toBeLessThanOrEqual(52);
}

async function shot(page: Page, name: string) {
  if (SHOTS) await page.screenshot({ path: `${SHOTS}/${name}-${page.viewportSize()!.width}.png`, fullPage: true });
}

for (const width of [360, 412]) {
  test.describe(`телефон ${width}`, () => {
    test.use({ viewport: { width, height: width === 360 ? 780 : 915 }, isMobile: true, hasTouch: true });
    test.beforeEach(async ({ page }) => {
      await page.clock.setFixedTime(FROZEN);
    });

    for (const [name, route] of SCREENS) {
      test(`${name}: без горизонтального переполнения`, async ({ page }) => {
        await page.goto(`${PHONE}#${route}`);
        await expect(page.locator("main h1, main input").first()).toBeVisible();
        await page.waitForTimeout(600); // поздние ответы фейка (обогащение, главы)
        await noOverflow(page);
        await shot(page, name);
      });
    }

    test("тайтл: «Продолжить» крупно, «Скачать всё» и «⋯» компактно, подписи телефона", async ({ page }) => {
      await page.goto(`${PHONE}#/title?dir=${B}`);
      const read = page.getByRole("button", { name: "Продолжить · гл. 372, стр. 12" });
      const all = page.getByRole("button", { name: /^Скачать всё · 374 гл\.$/ });
      const more = page.getByRole("button", { name: "Ещё действия" });
      await expect(read).toBeVisible();
      await expect(all).toBeVisible();
      await touchSize(read);
      await touchSize(all);
      await touchSize(more);
      // Второстепенное спрятано в «⋯», а не висит колонкой кнопок.
      await expect(page.getByRole("button", { name: "Недостающее · 2 гл." })).toHaveCount(0);
      await expect(page.getByRole("img", { name: /^Этот телефон · скачано гл\. 1–372/ })).toBeVisible();
      await expect(page.getByRole("button", { name: "Удалить с этого телефона…" })).toBeVisible();

      await more.click();
      await expect(page.getByRole("combobox", { name: "Куда скачать" })).toHaveValue("pc");
      await expect(page.getByRole("combobox", { name: "Куда скачать" }).locator("option").first()).toHaveText("на этот телефон");
      await expect(page.getByLabel("гл.", { exact: true })).toHaveValue("372"); // «С главы» — где остановились
      await page.getByRole("button", { name: "Недостающее · 2 гл." }).click();
      await expect(page.getByRole("dialog", { name: "Загрузки" }).getByText("Берсерк")).toBeVisible();
    });

    test("тайтл: «Продолжить» открывает читалку на той же странице", async ({ page }) => {
      await page.goto(`${PHONE}#/title?dir=${B}`);
      await page.getByRole("button", { name: /^Продолжить · гл\. 372/ }).click();
      await expect(page).toHaveURL(/#\/read\?dir=.*&p=11$/);
    });

    test("тайтл без глав здесь: где остановились и предложение скачать", async ({ page }) => {
      await page.goto(`${PHONE}#/title?uid=${encodeURIComponent("uid-Бродяга")}`);
      await expect(page.getByText("Остановились: гл. 120, стр. 5")).toBeVisible();
      await expect(page.getByText(/на этом телефоне глав нет — скачайте, чтобы читать/)).toBeVisible();
      await expect(page.getByRole("button", { name: /^Продолжить|^Читать/ })).toHaveCount(0);
    });

    test("«Моё»: «Продолжить» с карточки, фильтр «Не на этом телефоне»", async ({ page }) => {
      await page.goto(`${PHONE}#/mine`);
      await expect(page.getByRole("tab", { name: /^Не на этом телефоне/ })).toBeVisible();
      const go = page.getByRole("link", { name: "Продолжить «Берсерк»: гл. 372" });
      await expect(go).toBeVisible();
      expect((await go.boundingBox())!.height).toBeGreaterThanOrEqual(40);
      // Не скачано здесь — читать нечего, кнопки нет.
      await expect(page.getByRole("link", { name: /«Бродяга»: гл\./ })).toHaveCount(0);
      await go.click();
      await expect(page).toHaveURL(/#\/read\?dir=/);
    });
  });
}

test("ПК: на тайтле кнопка «Продолжить» и подписи «Этот ПК»", async ({ page }) => {
  await page.clock.setFixedTime(FROZEN);
  await page.goto(`/?fake=default#/title?dir=${B}`);
  await expect(page.getByRole("button", { name: "Продолжить · гл. 372, стр. 12" })).toBeVisible();
  await expect(page.getByRole("button", { name: "Недостающее · 2 гл." })).toBeVisible(); // ряд ПК не прячется
  await expect(page.getByRole("button", { name: "Ещё действия" })).toHaveCount(0); // «⋯» — только телефону
  await expect(page.getByRole("img", { name: /^Этот ПК · скачано/ })).toBeVisible();
  await expect(page.getByRole("combobox", { name: "Куда скачать" }).locator("option").first()).toHaveText("на этот ПК");
});

test("Главная: длинный чип «на «ALEX» гл. …» переносится и не вылезает из карточки (360)", async ({ browser }) => {
  const ctx = await browser.newContext({ viewport: { width: 360, height: 780 }, isMobile: true, hasTouch: true });
  const page = await ctx.newPage();
  await page.goto(PHONE + "#/");
  const hero = page.getByRole("article").filter({ hasText: "Продолжить чтение" }).first();
  const chip = hero.getByText(/гл\. 360–374/).first();
  await expect(chip).toBeVisible();
  // Как у пользователя: несколько отрезков на другом устройстве (2026-11-30).
  await chip.evaluate((el) => (el.textContent = "на «ALEX» гл. 1-244, 246-402, 404-417"));
  const long = hero.getByText("на «ALEX» гл. 1-244, 246-402, 404-417");
  const [c, h] = await Promise.all([long.boundingBox(), hero.boundingBox()]);
  expect(c && h && c.x + c.width <= h.x + h.width + 0.5).toBe(true);
  await ctx.close();
});
