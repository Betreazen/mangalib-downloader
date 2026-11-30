import AxeBuilder from "@axe-core/playwright";
import { expect, test } from "@playwright/test";

const enc = encodeURIComponent;
const read = (dir: string, ch: string, p = 0) => `/?fake=default#/read?dir=${enc(dir)}&ch=${enc(ch)}&p=${p}`;
const BERSERK = read("Берсерк", "Том 42 Глава 370", 0);
type Page = import("@playwright/test").Page;
// Счётчик есть всегда: в шапке при панелях и в углу без них.
const counter = (page: Page) => page.getByText(/^\d+ \/ \d+$/);
let wiggle = 0;
/** Разбудить панели (они гаснут через 2 с) и вернуть шапку. */
async function header(page: Page) {
  wiggle = (wiggle + 1) % 2;
  await page.mouse.move(300 + wiggle * 7, 300);
  return page.locator("header");
}

test("клавиши: → и пробел листают, [ ] меняют главу, RTL инвертирует", async ({ page }) => {
  await page.goto(BERSERK);
  await expect(counter(page)).toHaveText(/^1 \/ \d+$/);
  await page.keyboard.press("ArrowRight");
  await page.keyboard.press(" ");
  await expect(counter(page)).toHaveText(/^3 \//);
  await page.keyboard.press("ArrowLeft");
  await expect(counter(page)).toHaveText(/^2 \//);
  await page.keyboard.press("]");
  await expect((await header(page)).getByText("том 42 · гл. 371")).toBeVisible();
  await expect(counter(page)).toHaveText(/^1 \//);
  const rtl = (await header(page)).getByRole("button", { name: /справа налево/ });
  await rtl.click();
  await expect(rtl).toHaveAttribute("aria-pressed", "true");
  await page.keyboard.press("ArrowLeft"); // в RTL ← — вперёд
  await expect(counter(page)).toHaveText(/^2 \//);
});

test("назад через начало главы открывает предыдущую с последней страницы", async ({ page }) => {
  await page.goto(BERSERK);
  await expect(counter(page)).toHaveText(/^1 \//);
  await page.keyboard.press("ArrowLeft");
  await expect((await header(page)).getByText("том 41 · гл. 369")).toBeVisible();
  await expect(counter(page)).toHaveText(/^(\d+) \/ \1$/);
});

test("панели прячутся через 2 с; синтетический mousemove после тапа их не будит", async ({ browser }) => {
  const ctx = await browser.newContext({ hasTouch: true, viewport: { width: 1280, height: 820 } });
  const page = await ctx.newPage();
  await page.goto("http://localhost:5173" + BERSERK);
  await expect(page.locator("header")).toBeVisible();
  await expect(page.locator("header")).toBeHidden({ timeout: 4000 });
  // Тап по центру: панели появляются и не гаснут сразу (грабли v2: mousemove перед click).
  await page.touchscreen.tap(640, 420);
  await expect(page.locator("header")).toBeVisible();
  await page.waitForTimeout(2500);
  await expect(page.locator("header")).toBeVisible();
  await ctx.close();
});

/** Долистать гл. 370 до конца: карточка «Конец главы» открыта. Возвращает число страниц. */
async function toEndCard(page: Page) {
  await page.goto(read("Берсерк", "Том 42 Глава 370", 99)); // за краем → клэмп на 0
  await expect(counter(page)).toHaveText(/^1 \/ (\d+)$/);
  const total = Number((await counter(page).innerText()).split("/")[1]);
  for (let i = 1; i < total; i++) await page.keyboard.press("ArrowRight");
  await page.keyboard.press("ArrowRight");
  await expect(page.getByRole("dialog", { name: "Конец главы" }).getByText("Дальше: гл. 371")).toBeVisible();
  return total;
}
const endCard = (page: Page) => page.getByRole("dialog", { name: "Конец главы" });

test("конец главы: автопереход через 3 с, даже когда читалка перерисовывается", async ({ page }) => {
  await toEndCard(page);
  // Панели гаснут через 2 с и просыпаются от мыши: каждый такой рендер раньше
  // перезапускал таймер, и автопереход не наступал никогда.
  for (let i = 0; i < 3 && (await endCard(page).isVisible()); i++) {
    await page.mouse.move(300 + i * 9, 300);
    await page.waitForTimeout(2200);
  }
  await expect(endCard(page)).toBeHidden({ timeout: 500 });
  await expect((await header(page)).getByText("том 42 · гл. 371")).toBeVisible();
});

test("конец главы: Esc — остаться, второй раз карточка не всплывает, «вперёд» ведёт дальше", async ({ page }) => {
  await toEndCard(page);
  await page.keyboard.press("Escape");
  await expect(endCard(page)).toBeHidden();
  await page.waitForTimeout(3500); // автоперехода нет
  await expect((await header(page)).getByText("том 42 · гл. 370")).toBeVisible();
  await page.keyboard.press("ArrowRight");
  await expect((await header(page)).getByText("том 42 · гл. 371")).toBeVisible();
  await expect(endCard(page)).toBeHidden();
});

test("конец главы: ручной переход `]` закрывает карточку", async ({ page }) => {
  await toEndCard(page);
  await page.keyboard.press("]");
  await expect(endCard(page)).toBeHidden();
  await expect((await header(page)).getByText("том 42 · гл. 371")).toBeVisible();
  await page.waitForTimeout(3500); // и не уводит дальше в гл. 372
  await expect((await header(page)).getByText("том 42 · гл. 371")).toBeVisible();
});

test("конец главы: листание назад закрывает карточку", async ({ page }) => {
  const total = await toEndCard(page);
  await page.keyboard.press("ArrowLeft");
  await expect(endCard(page)).toBeHidden();
  await expect(counter(page)).toHaveText(`${total - 1} / ${total}`);
});

test("лупа на Shift, закладка ставится и снимается", async ({ page }) => {
  await page.goto(BERSERK);
  const img = page.getByRole("img", { name: "стр. 1" });
  await img.hover();
  await page.keyboard.down("Shift");
  await page.mouse.move(640, 400);
  await page.mouse.move(650, 410);
  await expect(page.locator(".rounded-full.border-accent-2")).toBeVisible();
  await page.keyboard.up("Shift");
  const bm = page.getByRole("button", { name: "Закладка" });
  await (await header(page)).getByRole("button", { name: "Закладка" }).click();
  await expect(bm).toHaveAttribute("aria-pressed", "true");
  await (await header(page)).getByRole("button", { name: "Закладка" }).click();
  await expect(bm).toHaveAttribute("aria-pressed", "false");
});

test("прогресс сохраняется при выходе — «Продолжить» в тайтле", async ({ page }) => {
  await page.goto(BERSERK);
  await expect(counter(page)).toHaveText(/^1 \//);
  await page.keyboard.press("ArrowRight");
  await page.keyboard.press("ArrowRight");
  await expect(counter(page)).toHaveText(/^3 \//);
  await page.keyboard.press("Escape");
  await expect(page.getByRole("link", { name: "▶ Продолжить: гл. 370, стр. 3" })).toBeVisible();
});

test("вебтун: вертикальный режим и тост «По страницам»", async ({ page }) => {
  await page.goto(read("Ванпанчмен", "Глава 12"));
  await expect(page.getByText("Похоже на вебтун — включён вертикальный режим")).toBeVisible();
  await expect(page.getByRole("img", { name: "стр. 6" })).toBeAttached();
  await page.getByRole("button", { name: "По страницам", exact: true }).click();
  await expect((await header(page)).getByRole("radiogroup", { name: "Масштаб" })).toBeVisible();
});

test("читалка: доступность", async ({ page }) => {
  await page.goto(BERSERK);
  await expect(counter(page)).toBeVisible();
  const r = await new AxeBuilder({ page }).analyze();
  const bad = r.violations.filter((v) => v.impact === "serious" || v.impact === "critical");
  expect(bad.map((v) => `${v.id}: ${v.nodes.map((n) => n.target).join(", ")}`)).toEqual([]);
});
