import AxeBuilder from "@axe-core/playwright";
import { expect, test, type Page } from "@playwright/test";

async function axe(page: Page) {
  const r = await new AxeBuilder({ page }).analyze();
  return r.violations.filter((v) => v.impact === "serious" || v.impact === "critical").map((v) => `${v.id}: ${v.nodes.map((n) => n.target).join(", ")}`);
}
const ready = (page: Page, theme = "dark") =>
  expect.poll(() => page.locator("h1").evaluate((e) => getComputedStyle(e).color)).toBe(theme === "light" ? "rgb(15, 16, 22)" : "rgb(233, 234, 240)");

test.describe("Моё", () => {
  test("сводка, фильтры в адресе, поиск внутри", async ({ page }) => {
    await page.goto("/?fake=default#/mine");
    await expect(page.getByText("Берсерк", { exact: true }).first()).toBeVisible();
    await page.getByRole("tab", { name: /Не на этом ПК/ }).click();
    await expect(page).toHaveURL(/#\/mine\?f=away$/);
    await expect(page.getByText("на телефоне гл. 1–60")).toHaveCount(2);
    // Только на телефоне (папки на ПК нет): имя из инвентаря S4.
    await expect(page.getByRole("link", { name: /Бродяга/ })).toBeVisible();
    await page.getByRole("tab", { name: /Все/ }).click();
    await page.getByLabel("Искать в моём").fill("монст");
    await expect(page.getByRole("link", { name: /Монстр/ }).first()).toBeVisible(); // карточка (+ кнопка «Читать»)
    await expect(page.getByRole("link", { name: /Берсерк/ })).toHaveCount(0);
  });

  test("«Докачать недостающее»: план → подтверждение → очередь", async ({ page }) => {
    await page.goto("/?fake=default#/mine");
    await page.getByRole("button", { name: "Докачать недостающее · 14 гл." }).click();
    const dlg = page.getByRole("dialog", { name: "Докачать недостающее" });
    await expect(dlg.getByText(/2 задания, 156 глав/)).toBeVisible();
    await dlg.getByRole("button", { name: "В очередь" }).click();
    await expect(page.getByRole("dialog", { name: "Загрузки" }).getByText("Ванпанчмен").first()).toBeVisible();
  });

  test("доступность", async ({ page }) => {
    await page.goto("/?fake=default#/mine");
    await expect(page.getByText("Берсерк", { exact: true }).first()).toBeVisible();
    await ready(page);
    expect(await axe(page)).toEqual([]);
  });
});

test.describe("Поиск", () => {
  test("результаты, 18+ скрыто, «в Моём», переход в тайтл с «← Поиск»", async ({ page }) => {
    await page.goto("/?fake=default#/search?q=%D0%B1%D0%B5%D1%80%D1%81%D0%B5%D1%80%D0%BA");
    await expect(page.getByText(/3 тайтла · 11 из 11 сайтов ответили/)).toBeVisible();
    await expect(page.getByText(/18\+ скрыто/)).toBeVisible();
    await expect(page.getByText("Берсерк страсти")).toHaveCount(0);
    await page.getByRole("link", { name: /^Берсерк в Моём/ }).click();
    await expect(page).toHaveURL(/#\/title\?norm=/);
    await expect(page.getByRole("heading", { level: 1, name: "Берсерк" })).toBeVisible();
    await expect(page.getByRole("link", { name: /← Поиск: «берсерк»/ })).toBeVisible();
  });

  test("18+ включено: адалт-тайтл виден и помечен", async ({ page }) => {
    await page.goto("/?fake=default#/");
    await page.evaluate(() => localStorage.setItem("mangadl.fake.settings", JSON.stringify({ adult: true })));
    await page.goto("/?fake=default#/search?q=%D0%B1%D0%B5%D1%80%D1%81%D0%B5%D1%80%D0%BA");
    await page.reload(); // смена одного hash не перезагружает страницу — фейк не перечитал бы настройки
    await expect(page.getByRole("link", { name: /Берсерк страсти/ })).toContainText("18+");
  });

  test("сайты не ответили: жёлтая кнопка раскрывает список", async ({ page }) => {
    await page.goto("/?fake=site-errors#/search?q=%D0%BC%D0%BE%D0%BD%D1%81%D1%82%D1%80");
    await page.getByRole("button", { name: /4 сайта не ответили/ }).click();
    await expect(page.getByText(/Сайт не ответил за 15 с/).first()).toBeVisible();
  });

  test("пустой поиск: недавние запросы, удаление и очистка", async ({ page }) => {
    await page.goto("/?fake=default#/search");
    await expect(page.getByRole("button", { name: "магическая битва", exact: true })).toBeVisible();
    await page.getByRole("button", { name: "Удалить «магическая битва»" }).click();
    await expect(page.getByRole("button", { name: "магическая битва", exact: true })).toHaveCount(0);
    await page.getByRole("button", { name: "фрирен", exact: true }).click();
    await expect(page).toHaveURL(/#\/search\?q=%D1%84/);
    await expect(page.getByLabel("Найти мангу")).toHaveValue("фрирен");
  });

  test("доступность (обе темы)", async ({ page }) => {
    for (const theme of ["dark", "light"]) {
      await page.goto(`/?fake=default&theme=${theme}#/search?q=%D0%B1%D0%B5%D1%80%D1%81%D0%B5%D1%80%D0%BA`);
      await expect(page.getByText(/3 тайтла/)).toBeVisible();
      expect(await axe(page)).toEqual([]);
    }
  });
});

test.describe("Топ-100", () => {
  test("тройка лидеров, список, клик ведёт в поиск", async ({ page }) => {
    await page.goto("/?fake=default#/top");
    await expect(page.getByRole("region", { name: "Тройка лидеров" }).getByText("Берсерк")).toBeVisible();
    await expect(page.getByText("обновлено 3 ч назад")).toBeVisible();
    await expect(page.getByText("ML 9,3 · 41k")).toBeVisible();
    await expect(page.getByText("Берсерк страсти")).toHaveCount(0); // 18+ скрыт
    await page.getByRole("link", { name: /Монолог фармацевта/ }).click();
    await expect(page).toHaveURL(/#\/search\?q=/);
  });

  test("«Обновить» пересобирает топ", async ({ page }) => {
    await page.goto("/?fake=default#/top");
    await page.getByRole("button", { name: "Обновить" }).click();
    await expect(page.getByRole("button", { name: "Собираю…" })).toBeDisabled();
    await expect(page.getByText(/обновлено (только что|1 мин назад)/)).toBeVisible({ timeout: 8000 });
  });

  test("доступность", async ({ page }) => {
    await page.goto("/?fake=default#/top");
    await expect(page.getByText("ML 9,3 · 41k")).toBeVisible();
    await ready(page);
    expect(await axe(page)).toEqual([]);
  });
});

test.describe("Тайтлы без папки на этом ПК (S1, D60)", () => {
  test("«Моё» → «Не на этом ПК»: тайтл из аккаунта, переход в тайтл по uid", async ({ page }) => {
    await page.goto("/?fake=default#/mine?f=away");
    await expect(page.getByText("в аккаунте · не скачано")).toBeVisible();
    await page.getByRole("link", { name: /Бродяга/ }).click();
    await expect(page).toHaveURL(/#\/title\?uid=/);
    await expect(page.getByRole("heading", { level: 1, name: "Бродяга" })).toBeVisible();
  });

  test("«Убрать из Моё» у тайтла без папки → подтверждение → карточки нет", async ({ page }) => {
    await page.goto("/?fake=default#/title?uid=uid-%D0%A5%D0%BE%D0%B4%D1%8F%D1%87%D0%B8%D0%B9%20%D0%B7%D0%B0%D0%BC%D0%BE%D0%BA");
    await expect(page.getByRole("heading", { level: 1, name: "Ходячий замок" })).toBeVisible();
    await page.getByRole("button", { name: "Убрать из «Моё»…" }).click();
    const dlg = page.getByRole("dialog", { name: "Убрать «Ходячий замок» из «Моё»?" });
    await expect(dlg.getByText(/удалятся на всех устройствах/)).toBeVisible();
    await dlg.getByRole("button", { name: "Убрать", exact: true }).click();
    await expect(page.getByText("«Ходячий замок» убран из «Моё»")).toBeVisible();
    await expect(page).toHaveURL(/#\/mine$/);
    await page.getByRole("tab", { name: /Не на этом ПК/ }).click();
    await expect(page.getByRole("link", { name: /Бродяга/ })).toBeVisible();
    await expect(page.getByRole("link", { name: /Ходячий замок/ })).toHaveCount(0);
  });

  test("Тайтл по uid: где остановился, закладки и «отслеживать» без глав на ПК", async ({ page }) => {
    await page.goto("/?fake=default#/title?uid=uid-%D0%91%D1%80%D0%BE%D0%B4%D1%8F%D0%B3%D0%B0");
    await expect(page.getByText("Остановились: гл. 120, стр. 5")).toBeVisible();
    await expect(page.getByText(/на этом ПК глав нет/)).toBeVisible();
    const marks = page.getByRole("list", { name: "Закладки" });
    await expect(marks.getByText("гл. 118, стр. 10 · дуэль")).toBeVisible();
    await marks.getByRole("button", { name: "Удалить закладку: гл. 118, стр. 10" }).click();
    await expect(marks).toHaveCount(0);
    const tracked = page.getByRole("switch", { name: "Отслеживать новые главы" });
    await expect(tracked).toBeChecked();
    await tracked.click();
    await expect(tracked).not.toBeChecked();
  });
});
