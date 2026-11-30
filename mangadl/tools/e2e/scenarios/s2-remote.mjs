// S2 × S4 на .exe: React-экраны на настоящих IPC S4 (устройства, инвентарь,
// удалённые команды). «Второе устройство» — device-sim того же пользователя.
//   1) ПК качает тайтл → телефон видит его главы в инвентаре;
//   2) телефон шлёт команду ПК → она встаёт в очередь с подписью «с …»,
//      итог (done) доходит до телефона;
//   3) Тайтл на ПК: «Где лежит» и выбор устройства → «Скачать всё» на
//      телефон → телефон выполняет → статус «готово» на экране ПК.
import { downloadAll, go, MOCK_TITLE, launchSignedIn } from "../lib/flows.mjs";

/** Повторять fn, пока не вернёт истину (синк асинхронный). */
async function until(what, fn, { timeout = 30_000, every = 1000 } = {}) {
  const deadline = Date.now() + timeout;
  let last;
  for (;;) {
    last = await fn();
    if (last) return last;
    if (Date.now() > deadline) throw new Error(`не дождались: ${what}`);
    await new Promise((r) => setTimeout(r, every));
  }
}

export default async function s2remote({ launch, server, deviceSim, journal, android }) {
  if (android) throw new Error("s2-remote — сценарий ПК");
  const { app, srv, email } = await launchSignedIn({ launch, server });
  const phone = deviceSim({ server: srv.url, name: "Телефон (сим)", session: await srv.devSession(email, "Телефон (сим)") });
  const me = "e2e-pc"; // device_id засеянного дома (launchSignedIn)
  let uid, mangaId, dir;

  await journal.step("ПК качает тайтл → телефон видит главы ПК", async () => {
    await downloadAll(app);
    const outputRoot = await app.invoke("default_output_dir");
    dir = (await app.invoke("library_list", { outputRoot })).find((t) => t.title === MOCK_TITLE).dir;
    const meta = (await app.invoke("library_title", { outputRoot, dir })).meta;
    uid = meta.uid;
    mangaId = meta.sources.mock;
    if (!uid) throw new Error("у тайтла нет uid");
    const inv = await until("инвентарь ПК у телефона", async () => {
      await app.invoke("sync_now").catch(() => {});
      const st = await phone.run("status");
      return st.inventory[uid]?.find((e) => e.device_id === me);
    });
    return { uid, label: inv.label };
  });

  await journal.step("Команда с телефона: очередь «с …» и итог у отправителя", async () => {
    const { id } = await phone.run("send", me, uid, "all", "--title", MOCK_TITLE, "--source", "mock", "--manga", mangaId);
    const sent = await until("итог команды у телефона", async () => {
      await app.invoke("sync_now").catch(() => {});
      const st = await phone.run("status");
      const s = st.sent.find((x) => x.id === id);
      return s?.status?.state === "done" ? s : null;
    }, { timeout: 60_000 });
    // Главы уже на диске: skip-existing, done = 0 — команда всё равно закрыта.
    await app.page.getByRole("button", { name: /Загрузки/ }).first().click();
    const sheet = app.page.getByRole("dialog", { name: "Загрузки" });
    await sheet.getByText(/с (телефона|«Телефон \(сим\)»)/).first().waitFor();
    await sheet.getByRole("button", { name: "Закрыть" }).click();
    return sent.status;
  });

  await journal.step("Тайтл: «Где лежит» и «Скачать всё» на телефон → «готово»", async () => {
    phone.serve("--exec", "fake", "--interval", "1");
    await go(app, /Моё/);
    await app.page.getByRole("link", { name: new RegExp(MOCK_TITLE) }).first().click();
    await app.page.getByRole("heading", { level: 1, name: MOCK_TITLE }).waitFor();
    await app.page.getByRole("heading", { name: "Где лежит" }).waitFor();
    const picker = app.page.getByLabel("Куда скачать");
    await picker.waitFor({ timeout: 30_000 });
    const target = (await picker.locator("option").allTextContents()).find((t) => /телефон/i.test(t));
    if (!target) throw new Error("в выборе устройства нет телефона");
    await picker.selectOption({ label: target });
    await app.page.getByRole("button", { name: /Скачать всё · \d+ гл\./ }).click();
    const sent = app.page.getByRole("list", { name: "Отправлено на другие устройства" });
    await until("«готово» на экране ПК", async () => {
      await app.invoke("sync_now").catch(() => {});
      return (await sent.getByText(/^готово/).count()) > 0;
    }, { timeout: 60_000 });
    return { target };
  });

  await journal.step("Без ошибок страницы", async () => {
    const errs = journal.apps.flatMap((a) => a.errors);
    if (errs.length) throw new Error(errs.map((e) => e.text).join("\n"));
  }, { app });
}
