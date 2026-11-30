// Телефон (mob: ≤ 700 px, фейк `&platform=android` — bootstrap.desktop = false):
// Настройки, панель Загрузок, шаг «Папка и тема», читалка. Ничего не вылезает
// вправо, кнопки — под палец, ПК-функций (трей, автозапуск, клавиши) нет.
import { expect, test, type Locator, type Page } from "@playwright/test";

const PHONE = "&platform=android";
const enc = encodeURIComponent;
const BERSERK = `/?fake=default${PHONE}#/read?dir=${enc("Берсерк")}&ch=${enc("Том 42 Глава 370")}&p=0`;

/** Ничего не вылезает за край экрана: ни прокрутки страницы, ни элементов.
 * Содержимое прокручиваемых по горизонтали полос (миниатюры читалки) не в счёт. */
async function noOverflow(page: Page) {
  const r = await page.evaluate(() => {
    const clipped = (el: Element) => {
      for (let p = el.parentElement; p && p !== document.body; p = p.parentElement) {
        if (getComputedStyle(p).overflowX === "visible") continue;
        const b = p.getBoundingClientRect();
        if (b.left >= -0.5 && b.right <= innerWidth + 0.5) return true;
      }
      return false;
    };
    const out = [...document.querySelectorAll("body *")]
      .filter((el) => {
        const b = el.getBoundingClientRect();
        return b.width > 0 && (b.right > innerWidth + 0.5 || b.left < -0.5) && !clipped(el);
      })
      .map((el) => `${el.tagName.toLowerCase()}.${String(el.className).slice(0, 50)}`);
    const doc = document.documentElement;
    return { scroll: doc.scrollWidth, client: doc.clientWidth, out };
  });
  expect(r.out).toEqual([]);
  expect(r.scroll).toBeLessThanOrEqual(r.client);
}

/** Целиком по ширине экрана и под палец: высота 40–48 px. */
async function tappable(page: Page, l: Locator) {
  await l.scrollIntoViewIfNeeded();
  const b = (await l.boundingBox())!;
  expect(b.x).toBeGreaterThanOrEqual(0);
  expect(b.x + b.width).toBeLessThanOrEqual(page.viewportSize()!.width);
  expect(b.height).toBeGreaterThanOrEqual(40);
  expect(b.height).toBeLessThanOrEqual(48);
}

const SECTIONS: [string, string][] = [
  ["account", "Профиль"],
  ["sites", "Входы на сайты"],
  ["download", "Скачивание"],
  ["reader", "Читалка"],
  ["privacy", "Приватность"],
  ["about", "О программе"],
];

for (const width of [360, 412]) {
  test.describe(`телефон ${width}`, () => {
    test.use({ viewport: { width, height: 780 }, isMobile: true, hasTouch: true });

    for (const [id, heading] of SECTIONS) {
      test(`Настройки → ${id}: без переполнения`, async ({ page }) => {
        await page.goto(`/?fake=default${PHONE}#/settings/${id}`);
        await expect(page.getByRole("heading", { level: 2, name: heading })).toBeVisible();
        await page.waitForTimeout(300); // догружаются устройства, состояния входов
        await noOverflow(page);
      });
    }

    test("Аккаунт: «Синхронизировать сейчас» целиком на экране, кнопки компактные", async ({ page }) => {
      await page.goto(`/?fake=default${PHONE}#/settings/account`);
      const sync = page.getByRole("button", { name: "Синхронизировать сейчас" });
      await tappable(page, sync);
      await expect(sync).toBeInViewport({ ratio: 1 });
      await tappable(page, page.getByRole("button", { name: "Сменить ник" }));
      await tappable(page, page.getByRole("button", { name: "Выйти на нём" }).first());
      await tappable(page, page.getByRole("button", { name: "Выйти", exact: true }));
      // ПК-импорт v2 (выбор папки/файла) на телефоне не показываем.
      await expect(page.getByText("Импорт из v2")).toHaveCount(0);
    });

    test("Аккаунт: смена ника не вылезает за край", async ({ page }) => {
      await page.goto(`/?fake=default${PHONE}#/settings/account`);
      await page.getByRole("button", { name: "Сменить ник" }).click();
      await expect(page.getByLabel("Новый ник")).toBeVisible();
      await noOverflow(page);
    });

    test("Скачивание: без трея и автозапуска, папка — «Память телефона»", async ({ page }) => {
      await page.goto(`/?fake=default${PHONE}#/settings/download`);
      await expect(page.getByText("Память телефона")).toBeVisible();
      await expect(page.getByText("Работать в трее")).toHaveCount(0);
      await expect(page.getByText("Запускать вместе с Windows")).toHaveCount(0);
      await expect(page.getByRole("button", { name: "Изменить" })).toHaveCount(0);
    });

    test("Читалка в Настройках: управление касаниями, без клавиш", async ({ page }) => {
      await page.goto(`/?fake=default${PHONE}#/settings/reader`);
      const dl = page.getByLabel("Управление касаниями");
      await expect(dl).toBeVisible();
      await expect(dl.getByText("Тап по центру")).toBeVisible();
      await expect(dl.getByText("Свайп")).toBeVisible();
      for (const key of ["Shift", "Ctrl + колесо", "← →, Пробел"]) await expect(page.getByText(key)).toHaveCount(0);
    });

    test("онбординг «Папка и тема»: без трея, автозапуска и выбора папки", async ({ page }) => {
      await page.goto(`/?fake=new-user${PHONE}#/welcome/setup`);
      await expect(page.getByRole("button", { name: "Готово" })).toBeVisible();
      await expect(page.getByText("Где хранится манга на этом телефоне")).toBeVisible();
      await expect(page.getByText(/этом ПК/)).toHaveCount(0);
      await expect(page.getByText("Работать в трее")).toHaveCount(0);
      await expect(page.getByText("Запускать вместе с Windows")).toHaveCount(0);
      await expect(page.getByRole("button", { name: "Выбрать…" })).toHaveCount(0);
      await noOverflow(page);
    });

    test("Загрузки: на весь экран, края симметричные, кнопки под палец", async ({ page }) => {
      await page.goto(`/?fake=downloading${PHONE}#/`);
      await page.getByRole("button", { name: /Загрузки/ }).first().click();
      const sheet = page.getByRole("dialog", { name: "Загрузки" });
      await expect(sheet.getByText("Сейчас")).toBeVisible();
      const b = (await sheet.boundingBox())!;
      expect(b.x).toBe(0);
      expect(b.width).toBe(width);
      // Белой полосы слева (border-l) и оттиска на телефоне нет.
      const edge = await sheet.evaluate((el) => {
        const s = getComputedStyle(el);
        return { left: s.borderLeftWidth, right: s.borderRightWidth, shadow: s.boxShadow };
      });
      expect(edge.left).toBe("0px");
      expect(edge.right).toBe("0px");
      // Tailwind оставляет прозрачные нулевые тени — видимой среди них быть не должно.
      expect(edge.shadow.replace(/rgba\(0, 0, 0, 0\) 0px 0px 0px 0px(, )?/g, "")).toMatch(/^(none)?$/);
      await noOverflow(page);
      await tappable(page, sheet.getByRole("button", { name: "Пауза" }));
      await tappable(page, sheet.getByRole("button", { name: "Отменить" }));
      await tappable(page, sheet.getByRole("button", { name: "Закрыть" }));
      await tappable(page, sheet.getByRole("button", { name: /Убрать «.+» из очереди/ }).first());
      await expect(sheet.getByText(/тяни за/)).toBeVisible();
    });

    test("читалка: панели без переполнения, тап по краю листает, «Главы» открывает список", async ({ page }) => {
      await page.goto(BERSERK);
      const header = page.locator("header");
      await expect(header.getByText(/^1 \/ \d+$/)).toBeVisible();
      await noOverflow(page);
      // ПК-кнопок (лупа, полный экран) на телефоне нет.
      await expect(page.getByRole("button", { name: "Полный экран (F)" })).toBeHidden();
      // Тап по правому краю — вперёд (панели остаются: тап не по центру).
      await page.touchscreen.tap(width - 20, 450);
      await expect(header.getByText(/^2 \/ \d+$/)).toBeVisible();
      await page.getByRole("button", { name: "Главы" }).click();
      const list = page.getByRole("complementary", { name: "Главы" });
      await expect(list).toBeInViewport();
      await expect(list.getByText(/на телефоне/)).toBeVisible();
      await expect(list.getByText("все клавиши")).toHaveCount(0);
      await noOverflow(page);
      await list.getByRole("button", { name: /гл\. 371/ }).click();
      await expect(list).toBeHidden();
      await expect(header.getByText("том 42 · гл. 371")).toBeVisible();
    });
  });
}

test.describe("ПК", () => {
  test("Читалка в Настройках — клавиши; онбординг — трей и автозапуск", async ({ page }) => {
    await page.goto("/?fake=default#/settings/reader");
    await expect(page.getByLabel("Клавиши")).toBeVisible();
    await expect(page.getByText("Ctrl + колесо")).toBeVisible();
    await expect(page.getByText("Тап по центру")).toHaveCount(0);
    await page.goto("/?fake=new-user#/welcome/setup");
    await expect(page.getByText("Куда качать мангу на этом ПК")).toBeVisible();
    await expect(page.getByText("Работать в трее")).toBeVisible();
    await expect(page.getByText("Запускать вместе с Windows")).toBeVisible();
  });
});
