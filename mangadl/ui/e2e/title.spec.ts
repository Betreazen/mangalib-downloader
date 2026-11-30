import AxeBuilder from "@axe-core/playwright";
import { expect, test } from "@playwright/test";
import { FROZEN } from "./fixtures";

const BERSERK = "/?fake=default#/title?dir=%D0%91%D0%B5%D1%80%D1%81%D0%B5%D1%80%D0%BA";

test.beforeEach(async ({ page }) => {
  await page.clock.setFixedTime(FROZEN);
});

test("Тайтл: лучший источник, недостающее, описание, альт. названия", async ({ page }) => {
  await page.goto(BERSERK);
  await expect(page.getByRole("button", { name: /Скачать всё · 374 гл\..*ReManga/ })).toBeVisible();
  await expect(page.getByRole("button", { name: "Недостающее · 2 гл." })).toBeEnabled();
  await expect(page.getByText("Кэнтаро Миура")).toBeVisible();
  await expect(page.getByText("Berserk · ベルセルク")).toBeVisible();
  await expect(page.getByRole("img", { name: /Этот ПК · скачано гл. 1–372/ })).toBeVisible();
});

test("«Недостающее» ставит 2 главы в очередь и открывает загрузки", async ({ page }) => {
  await page.goto(BERSERK);
  await page.getByRole("button", { name: "Недостающее · 2 гл." }).click();
  const sheet = page.getByRole("dialog", { name: "Загрузки" });
  await expect(sheet).toBeVisible();
  await expect(sheet.getByText("Берсерк")).toBeVisible();
});

test("«С главы…» качает с выбранной главы", async ({ page }) => {
  await page.goto(BERSERK);
  await page.getByRole("button", { name: "С главы…" }).click();
  await page.getByLabel("гл.", { exact: true }).fill("370");
  await page.getByRole("button", { name: "Скачать", exact: true }).click();
  await expect(page.getByRole("dialog", { name: "Загрузки" }).getByText("гл. 370–374").first()).toBeVisible();
});

test("Точнее: ветки, платная недоступна, выбор = нескачанные", async ({ page }) => {
  await page.goto(BERSERK + "&more=1");
  await expect(page.getByRole("radio", { name: /ReManga/ })).toHaveAttribute("aria-checked", "true");
  await expect(page.getByRole("radio", { name: /Шайтан-перевод/ })).toBeVisible();
  await expect(page.getByText("2 гл. выбрано", { exact: false })).toBeVisible();
  // Оценка размера по средним скачанным главам (Q-S2-6): 2 гл. × ~4–5 МБ.
  await expect(page.getByText(/выбрано · ~\d+ МБ/)).toBeVisible();
  await page.getByLabel("Диапазон глав").fill("363");
  await expect(page.getByRole("checkbox", { name: "Глава 363" })).toBeDisabled();
  await expect(page.getByText("платная")).toBeVisible();
  await page.getByRole("radio", { name: /Berserk Team/ }).click();
  await page.getByLabel("Диапазон глав").fill("");
  await expect(page.getByRole("checkbox", { name: "Глава 300" })).toBeVisible();
  await expect(page.getByText(/выбрано · ReManga, Berserk Team/)).toBeVisible();
});

test("смена источника до ответа: поздний ответ старого не подменяет главы (спека § 6.1)", async ({ page }) => {
  await page.goto(BERSERK + "&more=1");
  await expect(page.getByRole("checkbox", { name: "Глава 374" })).toBeVisible();
  // MangaLib отвечает за 900 мс, Senkuro за 250: щёлкаем MangaLib и сразу Senkuro.
  await page.getByRole("radio", { name: /MangaLib/ }).click();
  await page.getByRole("radio", { name: /Senkuro/ }).click();
  await expect(page.getByRole("checkbox", { name: "Глава 370" })).toBeVisible();
  await page.waitForTimeout(1200); // ответ MangaLib пришёл
  await expect(page.getByRole("radio", { name: /Senkuro/ })).toHaveAttribute("aria-checked", "true");
  await expect(page.getByRole("checkbox", { name: "Глава 372" })).toHaveCount(0); // у MangaLib 372, у Senkuro 370
  await expect(page.getByText(/выбрано · Senkuro/)).toBeVisible();
});

for (const theme of ["dark", "light"]) {
  test(`Тайтл: доступность (${theme})`, async ({ page }) => {
    await page.goto(BERSERK.replace("default", `default&theme=${theme}`) + "&more=1");
    await expect(page.getByRole("checkbox", { name: "Глава 374" })).toBeVisible();
    const fg = theme === "light" ? "rgb(15, 16, 22)" : "rgb(233, 234, 240)";
    await expect.poll(() => page.locator("h1").evaluate((e) => getComputedStyle(e).color)).toBe(fg);
    const r = await new AxeBuilder({ page }).analyze();
    const bad = r.violations.filter((v) => v.impact === "serious" || v.impact === "critical");
    expect(bad.map((v) => `${v.id}: ${v.nodes.map((n) => n.target).join(", ")}`)).toEqual([]);
  });
}

test("«на телефоне ▾» → «Скачать всё» шлёт команду; статус в «Где лежит»", async ({ page }) => {
  await page.goto(BERSERK);
  await expect(page.getByRole("img", { name: "Телефон · скачано гл. 360–374" })).toBeVisible();
  await page.getByLabel("Куда скачать").selectOption({ label: "на телефоне" });
  // «Недостающее» — относительно телефона: у него только 360–374.
  await expect(page.getByRole("button", { name: /Недостающее · 359 гл\./ })).toBeVisible();
  await page.getByRole("button", { name: /Скачать всё/ }).click();
  await expect(page.getByText(/Отправлено на телефоне/)).toBeVisible();
  const sent = page.getByRole("list", { name: "Отправлено на другие устройства" });
  await expect(sent.getByText("готово · 3 главы")).toBeVisible();
});

test("правило «Только выбранные» показывает галочку тайтла", async ({ page }) => {
  await page.goto("/?fake=default#/settings/download");
  await page.getByRole("radiogroup", { name: "Новые главы отслеживаемых" }).getByRole("radio", { name: "Только выбранные" }).click();
  // Без перезагрузки: состояние фейка живёт до reload.
  await page.evaluate((h) => (location.hash = h), new URL(BERSERK, "http://x").hash);
  const sw = page.getByRole("switch", { name: "Качать новые на этом устройстве" });
  await expect(sw).toBeVisible();
});

test("D65: «Удалить с этого ПК…» → подтверждение → удалено, возврат в «Моё»", async ({ page }) => {
  await page.goto(BERSERK);
  await page.getByRole("button", { name: "Удалить с этого ПК…" }).click();
  const dlg = page.getByRole("dialog", { name: /Удалить 372 главы \(~\d+ МБ\) с диска\?/ });
  await expect(dlg.getByText("Прогресс и закладки останутся в аккаунте.")).toBeVisible();
  await dlg.getByRole("button", { name: "Удалить", exact: true }).click();
  await expect(page.getByText("«Берсерк» удалён с этого ПК")).toBeVisible();
  await expect(page).toHaveURL(/#\/mine$/);
  // Тайтл остался в аккаунте: плитка «Не на этом ПК» ведёт по uid.
  await page.getByRole("tab", { name: /Не на этом ПК/ }).click();
  await expect(page.locator('a[href*="/title?uid="]', { hasText: "Берсерк" }).first()).toBeVisible();
});

test("«Удалить с этого ПК…» + «Убрать и из Моё» → тайтла нет нигде в «Моё»", async ({ page }) => {
  await page.goto(BERSERK);
  await page.getByRole("button", { name: "Удалить с этого ПК…" }).click();
  const dlg = page.getByRole("dialog");
  const forget = dlg.getByRole("checkbox", { name: /Убрать и из «Моё»/ });
  await expect(forget).not.toBeChecked();
  await forget.check();
  await expect(dlg.getByText("Прогресс и закладки удалятся на всех устройствах.")).toBeVisible();
  await dlg.getByRole("button", { name: "Удалить", exact: true }).click();
  await expect(page.getByText("«Берсерк» удалён с этого ПК и из «Моё»")).toBeVisible();
  await expect(page).toHaveURL(/#\/mine$/);
  await page.getByRole("tab", { name: /Не на этом ПК/ }).click();
  await expect(page.getByText("Бродяга").first()).toBeVisible();
  await expect(page.locator('a[href*="/title?"]', { hasText: "Берсерк" })).toHaveCount(0);
  await page.getByRole("tab", { name: /^Все/ }).click();
  await expect(page.locator('a[href*="/title?"]', { hasText: "Берсерк" })).toHaveCount(0);
});

test("D65: «Отмена» в диалоге удаления ничего не удаляет", async ({ page }) => {
  await page.goto(BERSERK);
  await page.getByRole("button", { name: "Удалить с этого ПК…" }).click();
  await page.getByRole("button", { name: "Отмена" }).click();
  await expect(page.getByRole("dialog")).toHaveCount(0);
  await expect(page.getByRole("img", { name: /Этот ПК · скачано гл. 1–372/ })).toBeVisible();
});

test("D65: карточка источника показывает название с сайта; «Перекачать» ставит в очередь", async ({ page }) => {
  await page.goto(BERSERK + "&more=1");
  await expect(page.getByRole("radio", { name: /MangaLib.*Berserk · ベルセルク/ })).toBeVisible();
  await expect(page.getByRole("checkbox", { name: "Глава 374" })).toBeVisible();
  // По умолчанию выбраны нескачанные — заменять нечего, кнопки нет.
  await expect(page.getByRole("button", { name: /Перекачать/ })).toHaveCount(0);
  await page.getByRole("button", { name: "Все", exact: true }).click();
  await page.getByRole("button", { name: /Перекачать с ReManga · \d+ гл\./ }).click();
  await expect(page.getByRole("dialog", { name: "Загрузки" }).getByText("Берсерк").first()).toBeVisible();
});

for (const width of [1280, 900]) {
  test(`Точнее: список глав тянется на всю колонку, прокрутка внутри (${width}px)`, async ({ page }) => {
    await page.setViewportSize({ width, height: 820 });
    await page.goto(BERSERK + "&more=1");
    await expect(page.getByRole("checkbox", { name: "Глава 374" })).toBeVisible();
    const col = page.getByRole("region", { name: "Главы" });
    const list = col.locator(".overflow-y-auto");
    const c = (await col.boundingBox())!;
    const l = (await list.boundingBox())!;
    expect(c.y + c.height - (l.y + l.height)).toBeLessThanOrEqual(4); // без пустоты внизу
    expect(l.height).toBeGreaterThanOrEqual(430);
    expect(await list.evaluate((e) => e.scrollHeight > e.clientHeight)).toBe(true);
  });
}
