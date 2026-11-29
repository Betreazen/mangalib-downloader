// Общие шаги сценариев на текущем Svelte-UI (ПК и узкий экран телефона).
// При переходе на React (S2) правится этот файл, а не каждый сценарий.

export const MOCK_TITLE = "Тестовая манга E2E";
/** «Библиотека» на ПК = «Книги» в нижних вкладках телефона. */
export const LIBRARY = /Библиотека|Книги/;

/** Приложение загрузилось (app_bootstrap отработал): корень .app на экране. */
export async function waitReady(app, timeout = 30_000) {
  await app.page.locator(".app").waitFor({ timeout });
}

/** Раздел: верхнее меню на ПК; на узком экране — нижние вкладки или лист «Ещё». */
export async function go(app, name) {
  const top = app.page.locator("nav.top");
  if (await top.isVisible()) return top.getByRole("button", { name }).click();
  const tab = app.page.locator("nav.tabs").getByRole("button", { name });
  if (await tab.count()) return tab.click();
  await app.page.locator("nav.tabs").getByRole("button", { name: /Ещё/ }).click();
  await app.page.locator(".sheet").getByRole("button", { name }).click();
}

/**
 * Поиск → тайтл → «Все» → скачать → ждать отчёт. `nth` — какой это по счёту
 * завершённый джоб в сессии (история в Загрузках растёт сверху).
 * → числа свежего отчёта.
 */
export async function downloadAll(app, { query = "тестовая", title = MOCK_TITLE, chapters = 3, nth = 1, timeout } = {}) {
  // Эмулятор: туннель adb reverse изредка «глотает» запрос — ядро рвёт его по
  // read/connect-таймауту (30 с) и повторяет. Ждём с запасом на один ретрай.
  timeout ??= app.platform === "android" ? 180_000 : 60_000;
  await go(app, /Поиск/);
  // «Поиск» при открытом тайтле возвращает в тайтл — выходим к строке поиска.
  const back = app.page.getByRole("button", { name: "← Назад" });
  if (await back.isVisible()) await back.click();
  await app.fill("section.search input", query);
  await app.click("Найти");
  await app.waitText(title);
  await app.click("Открыть →");
  await app.waitText(`глав ${chapters}`);
  await app.click("Все");
  await app.page.getByRole("button", { name: new RegExp(`Скачать ${chapters} глав`) }).click();
  await go(app, /Загрузки/);
  const items = app.page.locator(".done-item");
  await items.nth(nth - 1).waitFor({ timeout });
  const report = items.first(); // свежий — сверху
  if (!(await report.locator(".chip.ok").count())) throw new Error(`джоб не «готово»: ${await report.innerText()}`);
  const num = async (label) => {
    const row = report.locator("tr", { hasText: label });
    return (await row.count()) ? Number((await row.first().locator("td.num").innerText()).trim()) : 0;
  };
  return { done: await num("Скачано глав"), skipped: await num("Пропущено"), locked: await num("Платных") };
}

/** Библиотека → тайтл → «Читать»/«Продолжить» → первая картинка загрузилась. */
export async function openReader(app, title = MOCK_TITLE) {
  await go(app, LIBRARY);
  await app.page.locator("button.card", { hasText: title }).click();
  await app.page.getByRole("button", { name: /▶ (Читать|Продолжить)/ }).click();
  const img = app.page.locator("img[alt^='стр.']").first();
  await img.waitFor();
  await app.page.waitForFunction((el) => el.complete && el.naturalWidth > 0, await img.elementHandle());
}
