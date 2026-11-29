// S2 этап A: React-каркас в настоящем .exe против mock-сайта.
// Сборка фронта с мостом к S1 (команд S1 в бэкенде ещё нет):
//   VITE_S1_BRIDGE=1 node tools/e2e/build.mjs && node tools/e2e/run.mjs s2-shell --port 9222
// Проверяет: React грузится под custom-protocol и CSP, v2-команды ходят в
// настоящее ядро (изолированная пустая библиотека), каркас и Ctrl K живы.
export default async function s2Shell({ launch, journal, live }) {
  if (live) throw new Error("s2-shell рассчитан на mock-режим (без --live)");
  const app = await launch();

  await journal.step("Главная React открылась", async () => {
    await app.page.getByRole("heading", { level: 1, name: "Главная" }).waitFor();
    await app.waitText("Пока нечего продолжать");
  });

  await journal.step("Тема ставится до первого кадра (inline-скрипт прошёл CSP)", async () => {
    const theme = await app.page.evaluate(() => document.documentElement.dataset.theme);
    if (theme !== "dark") throw new Error(`data-theme=${theme}`);
  });

  await journal.step("Сайдбар: переход в Топ-100", async () => {
    await app.page.getByRole("navigation", { name: "Разделы" }).getByRole("link", { name: "Топ-100" }).click();
    await app.page.getByRole("heading", { level: 1, name: "Топ-100" }).waitFor();
  });

  await journal.step("Ctrl K открывает палитру", async () => {
    await app.page.keyboard.press("Control+KeyK");
    await app.page.getByRole("dialog").getByRole("combobox").waitFor();
    await app.page.keyboard.press("Escape");
  });

  await journal.step("Без ошибок страницы", async () => {
    if (app.errors.length) throw new Error(app.errors.map((e) => e.text).join("\n"));
  });
}
