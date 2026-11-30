// Онбординг на телефоне (mob: ≤ 700 px): одна колонка без горизонтальной
// прокрутки, кнопка входа и ошибка — на первом экране. Снимки для отчёта —
// при SHOTS=<папка>.
import { expect, test, type Locator, type Page } from "@playwright/test";

const SHOTS = process.env.SHOTS;

/** Ничего не вылезает вправо: ни прокрутки, ни элементов за краем экрана. */
async function noOverflow(page: Page) {
  const r = await page.evaluate(() => {
    const doc = document.documentElement;
    const out = [...document.querySelectorAll("body *")]
      .filter((el) => {
        const b = el.getBoundingClientRect();
        return b.width > 0 && (b.right > innerWidth + 0.5 || b.left < -0.5);
      })
      .map((el) => `${el.tagName.toLowerCase()}.${String(el.className).slice(0, 40)}`);
    return { scroll: doc.scrollWidth, client: doc.clientWidth, out };
  });
  expect(r.out).toEqual([]);
  expect(r.scroll).toBeLessThanOrEqual(r.client);
}

/** Целиком в пределах экрана (первый экран, без прокрутки). */
async function inViewport(page: Page, l: Locator) {
  const b = (await l.boundingBox())!;
  const v = page.viewportSize()!;
  expect(b.x).toBeGreaterThanOrEqual(0);
  expect(b.y).toBeGreaterThanOrEqual(0);
  expect(b.x + b.width).toBeLessThanOrEqual(v.width);
  expect(b.y + b.height).toBeLessThanOrEqual(v.height);
}

async function apart(a: Locator, b: Locator) {
  const x = (await a.boundingBox())!;
  const y = (await b.boundingBox())!;
  const overlap = x.x < y.x + y.width && y.x < x.x + x.width && x.y < y.y + y.height && y.y < x.y + x.height;
  expect(overlap).toBe(false);
}

async function shot(page: Page, name: string) {
  if (SHOTS) await page.screenshot({ path: `${SHOTS}/${name}-${page.viewportSize()!.width}.png`, fullPage: true });
}

for (const width of [360, 412]) {
  test.describe(`телефон ${width}`, () => {
    test.use({ viewport: { width, height: 780 }, isMobile: true, hasTouch: true });

    test("вход: одна колонка, кнопка на первом экране, заголовки её не перекрывают", async ({ page }) => {
      await page.goto("/?fake=new-user#/welcome/login");
      const btn = page.getByRole("button", { name: /Войти через Google/ });
      await expect(btn).toBeVisible();
      await noOverflow(page);
      await inViewport(page, btn);
      await apart(page.getByRole("heading", { level: 1, name: "Войди, чтобы начать" }), btn);
      await apart(page.getByText("Манга с 13 сайтов в одном месте"), btn);
      await inViewport(page, page.getByText(/Откроется браузер/));
      await shot(page, "login");
    });

    test("ошибка входа offline — человеческим текстом и на первом экране", async ({ page }) => {
      await page.goto("/?fake=new-user-offline#/welcome/login");
      await page.getByRole("button", { name: /Войти через Google/ }).click();
      const alert = page.getByRole("alert");
      await expect(alert).toHaveText("Нет связи с сервером — проверь интернет и попробуй снова.");
      await noOverflow(page);
      await inViewport(page, alert);
      await inViewport(page, page.getByRole("button", { name: /Войти через Google/ }));
      await shot(page, "login-offline");
    });

    test("ник и 18+", async ({ page }) => {
      await page.goto("/?fake=new-user#/welcome/nick");
      await page.getByLabel("Ник").fill("kuro");
      await expect(page.getByText("подходит")).toBeVisible();
      await noOverflow(page);
      await expect(page.getByRole("button", { name: "Дальше" })).toBeInViewport();
      await shot(page, "nick");
    });

    test("импорт v2", async ({ page }) => {
      await page.goto("/?fake=new-user#/welcome/import");
      await expect(page.getByText("1 318")).toBeVisible();
      await noOverflow(page);
      await shot(page, "import");
    });

    test("папка и тема", async ({ page }) => {
      await page.goto("/?fake=new-user#/welcome/setup");
      await expect(page.getByRole("button", { name: "Готово" })).toBeVisible();
      await noOverflow(page);
      await shot(page, "setup");
    });
  });
}
