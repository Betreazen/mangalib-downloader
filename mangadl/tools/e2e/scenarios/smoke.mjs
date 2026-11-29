// Смоук на текущем Svelte-UI против mock-сайта:
// запуск → изоляция → поиск → тайтл → скачка → библиотека → читалка.
import fs from "node:fs";
import path from "node:path";

const TITLE = "Тестовая манга E2E";
const nav = (app, name) => app.page.locator("nav.top").getByRole("button", { name }).click();

export default async function smoke({ launch, journal, live }) {
  if (live) throw new Error("smoke рассчитан на mock-режим (без --live)");
  const app = await launch();

  await journal.step("Запуск: окно и реестр из одного mock", async () => {
    await app.waitText("MangaDL");
    const boot = await app.invoke("app_bootstrap");
    const ids = boot.sources.map((s) => s.id);
    if (ids.join() !== "mock") throw new Error(`реестр не mock: ${ids}`);
    const out = await app.invoke("default_output_dir");
    if (path.resolve(out) !== path.resolve(app.outputRoot)) throw new Error(`вывод не изолирован: ${out}`);
    return { sources: ids, outputRoot: out };
  });

  await journal.step("Поиск по всем", async () => {
    await app.fill("section.search input", "тестовая");
    await app.click("Найти");
    await app.waitText(TITLE);
  });

  await journal.step("Открыть тайтл", async () => {
    await app.click("Открыть →");
    await app.waitText("глав 3");
  });

  await journal.step("Скачать все главы", async () => {
    await app.click("Все");
    await app.page.getByRole("button", { name: /Скачать 3 глав/ }).click();
    await nav(app, /Загрузки/);
    await app.waitText("готово", 60_000);
    const done = await app.page.locator("tr", { hasText: "Скачано глав" }).locator("td.num").innerText();
    if (done.trim() !== "2") throw new Error(`скачано глав ${done}, ждали 2 (третья платная)`);
  });

  await journal.step("Файлы легли в изолированную папку", async () => {
    const lib = path.join(app.outputRoot, "Library");
    const titles = fs.readdirSync(lib);
    const chapters = fs.readdirSync(path.join(lib, titles[0])).filter((f) => !f.endsWith(".json"));
    if (chapters.length !== 2) throw new Error(`глав на диске ${chapters.length}: ${chapters}`);
    return { titles, chapters };
  });

  await journal.step("Библиотека → читалка", async () => {
    await nav(app, /Библиотека/);
    await app.page.locator("button.card", { hasText: TITLE }).click();
    await app.click("▶ Читать");
    const img = app.page.locator('img[alt="стр. 1"]');
    await img.waitFor();
    await app.page.waitForFunction((el) => el.complete && el.naturalWidth > 0, await img.elementHandle());
  });

  await journal.step("Без ошибок страницы", async () => {
    if (app.errors.length) throw new Error(app.errors.map((e) => e.text).join("\n"));
  });
}
