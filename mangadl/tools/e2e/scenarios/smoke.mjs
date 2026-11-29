// Смоук на React-UI (S2) против mock-сайта:
// запуск → изоляция → поиск → тайтл → скачка → файлы → Моё → читалка.
// До склейки с S1 фронт собирается с мостом: VITE_S1_BRIDGE=1 node tools/e2e/build.mjs
import fs from "node:fs";
import path from "node:path";

const TITLE = "Тестовая манга E2E";
const nav = (app, name) => app.page.getByRole("navigation", { name: "Разделы" }).getByRole("link", { name }).click();

export default async function smoke({ launch, journal, live }) {
  if (live) throw new Error("smoke рассчитан на mock-режим (без --live)");
  const app = await launch();

  await journal.step("Запуск: окно и реестр из одного mock", async () => {
    await app.page.getByRole("heading", { level: 1, name: "Главная" }).waitFor();
    const boot = await app.invoke("app_bootstrap");
    const ids = boot.sources.map((s) => s.id);
    if (ids.join() !== "mock") throw new Error(`реестр не mock: ${ids}`);
    const out = await app.invoke("default_output_dir");
    if (path.resolve(out) !== path.resolve(app.outputRoot)) throw new Error(`вывод не изолирован: ${out}`);
    return { sources: ids, outputRoot: out };
  });

  await journal.step("Поиск по всем", async () => {
    await nav(app, "Поиск");
    await app.page.getByLabel("Найти мангу").fill("тестовая");
    await app.page.keyboard.press("Enter");
    await app.page.getByRole("link", { name: new RegExp(TITLE) }).waitFor();
  });

  await journal.step("Открыть тайтл", async () => {
    await app.page.getByRole("link", { name: new RegExp(TITLE) }).click();
    await app.page.getByRole("heading", { level: 1, name: TITLE }).waitFor();
    await app.page.getByRole("button", { name: /Скачать всё · 3 гл\./ }).waitFor({ timeout: 30_000 });
  });

  await journal.step("Скачать все главы", async () => {
    await app.page.getByRole("button", { name: /Скачать всё/ }).click();
    const sheet = app.page.getByRole("dialog", { name: "Загрузки" });
    await sheet.getByText("готово 2").waitFor({ timeout: 60_000 });
    await sheet.getByText("платных 1").waitFor(); // третья глава платная
    await sheet.getByRole("button", { name: "Закрыть" }).click();
  });

  await journal.step("Файлы легли в изолированную папку", async () => {
    const lib = path.join(app.outputRoot, "Library");
    const titles = fs.readdirSync(lib);
    const chapters = fs.readdirSync(path.join(lib, titles[0])).filter((f) => !f.endsWith(".json"));
    if (chapters.length !== 2) throw new Error(`глав на диске ${chapters.length}: ${chapters}`);
    return { titles, chapters };
  });

  await journal.step("Моё → тайтл → читалка", async () => {
    await nav(app, "Моё");
    await app.page.getByRole("link", { name: new RegExp(TITLE) }).first().click();
    await app.page.getByRole("link", { name: /Читать с начала|Продолжить/ }).click();
    const img = app.page.getByRole("img", { name: "стр. 1" });
    await img.waitFor();
    // Страница пришла через asset-протокол (convertFileSrc + scope library_title).
    await app.page.waitForFunction((el) => el.complete && el.naturalWidth > 0, await img.elementHandle());
  });

  await journal.step("Без ошибок страницы", async () => {
    if (app.errors.length) throw new Error(app.errors.map((e) => e.text).join("\n"));
  });
}
