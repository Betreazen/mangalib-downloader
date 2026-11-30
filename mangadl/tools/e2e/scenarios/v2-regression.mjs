// Регрессия функций v2 на .exe (ПК, mock) на React-фронте S2: то, что он
// обязан сохранить из v2. Прогресс и закладка читалки пишутся в state.json, повторная
// скачка пропускает готовые главы, настройки переживают перезапуск.
// Шаг «тема переживает перезапуск» нашёл баг v2 (S5-03): $effect сохранения в
// App.svelte при монтировании пишет дефолты поверх localStorage раньше, чем
// app_bootstrap их прочтёт, — тема, CBZ и ВЫБРАННАЯ ПАПКА сбрасываются.
import { downloadAll, go, openReader, MOCK_TITLE, waitShell, LIBRARY, launchSignedIn } from "../lib/flows.mjs";

export default async function v2regression({ launch, server, journal, android }) {
  if (android) throw new Error("v2-regression — сценарий ПК (перезапуск с той же папкой данных)");
  const signed = await launchSignedIn({ launch, server });
  let app = signed.app;
  let outputRoot, dir;

  await journal.step("Скачать тайтл", async () => {
    await waitShell(app);
    outputRoot = await app.invoke("default_output_dir");
    const r = await downloadAll(app);
    if (r.done !== 2) throw new Error(`скачано ${r.done}`);
    dir = (await app.invoke("library_list", { outputRoot })).find((t) => t.title === MOCK_TITLE).dir;
    return r;
  });

  await journal.step("Повторная скачка пропускает готовые главы", async () => {
    const r = await downloadAll(app, { nth: 2 });
    if (r.done !== 0 || r.skipped !== 2) throw new Error(`отчёт ${JSON.stringify(r)}, ждали 0 скачано / 2 пропущено`);
    return r;
  });

  await journal.step("Читалка: листание, закладка, прогресс в state.json", async () => {
    await openReader(app);
    await app.page.keyboard.press("ArrowRight");
    await app.page.getByText(/^2 \/ \d+$/).waitFor();
    // Панели читалки гаснут через 2 с — будим мышью и ставим закладку.
    await app.page.mouse.move(400, 300);
    await app.page.mouse.move(410, 305);
    await app.page.getByRole("button", { name: "Закладка" }).click();
    await app.page.keyboard.press("Escape"); // закрытие пишет финальный прогресс
    // Прогресс пишется с дебаунсом — ждём, пока дойдёт до диска.
    const deadline = Date.now() + 10_000;
    let st;
    do {
      st = await app.invoke("state_get", { outputRoot, dir });
      if (st.progress && Object.keys(st.bookmarks).length) break;
      await new Promise((r) => setTimeout(r, 300));
    } while (Date.now() < deadline);
    if (!st.progress) throw new Error("прогресс не записан");
    if (Object.keys(st.bookmarks).length !== 1) throw new Error(`закладок ${Object.keys(st.bookmarks).length}`);
    return { progress: st.progress, bookmarks: Object.keys(st.bookmarks) };
  });

  await journal.step("Тема меняется и переживает перезапуск", async () => {
    await go(app, /Настройки/);
    const before = await app.page.evaluate(() => document.documentElement.dataset.theme);
    const target = before === "light" ? "Тушь" : "Бумага";
    await app.page.getByRole("radiogroup", { name: "Тема" }).getByRole("radio", { name: target }).click();
    await app.page.waitForFunction((b) => document.documentElement.dataset.theme !== b, before);
    const after = await app.page.evaluate(() => document.documentElement.dataset.theme);
    if (after === before) throw new Error("тема не переключилась");
    const home = app.home;
    await app.close({ keepHome: true });
    app = await launch({ device: 1, home, env: signed.env });
    await waitShell(app);
    // Настройки применяются после app_bootstrap — даём им секунду-другую.
    await app.page
      .waitForFunction((t) => document.documentElement.dataset.theme === t, after, { timeout: 5000 })
      .catch(() => {});
    const restored = await app.page.evaluate(() => document.documentElement.dataset.theme);
    if (restored !== after) {
      const ls = await app.page.evaluate(() => localStorage.getItem("mangadl.device.v3"));
      throw new Error(`после перезапуска тема ${restored}, ждали ${after}; localStorage: ${ls}`);
    }
    return { before, after, restored };
  });

  await journal.step(
    "«Продолжить» открывает читалку с сохранённого места",
    async () => {
      await go(app, LIBRARY);
      await app.page.getByRole("link", { name: new RegExp(MOCK_TITLE) }).first().click();
      await app.page.getByRole("link", { name: /▶ Продолжить/ }).click();
      await app.page.getByText(/^2 \/ \d+$/).waitFor();
    },
    { app },
  );

  await journal.step("Без ошибок страницы", async () => {
    const errs = journal.apps.flatMap((a) => a.errors);
    if (errs.length) throw new Error(errs.map((e) => e.text).join("\n"));
  }, { app });
}
