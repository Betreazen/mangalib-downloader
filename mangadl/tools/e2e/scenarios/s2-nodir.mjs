// D60 на .exe: тайтл, скачанный только на ПК-A, на ПК-B (тот же пользователь,
// папки нет) виден в «Моё» → «Не на этом ПК»; в тайтле — где остановился,
// закладка и «Отслеживать» из аккаунта; снятие «Отслеживать» на B доходит до A.
import { downloadAll, go, openReader, MOCK_TITLE, launchSignedIn } from "../lib/flows.mjs";

async function until(what, fn, { timeout = 30_000, every = 700 } = {}) {
  const deadline = Date.now() + timeout;
  for (;;) {
    const v = await fn();
    if (v) return v;
    if (Date.now() > deadline) throw new Error(`не дождались: ${what}`);
    await new Promise((r) => setTimeout(r, every));
  }
}

export default async function s2nodir({ launch, server, journal, android }) {
  if (android) throw new Error("s2-nodir — сценарий ПК");
  const a = await launchSignedIn({ launch, server }, { name: "pc-a" });
  let outputRoot, dir;

  await journal.step("ПК-A: скачать, прочитать стр. 2, закладка, «Отслеживать»", async () => {
    await downloadAll(a.app);
    outputRoot = await a.app.invoke("default_output_dir");
    dir = (await a.app.invoke("library_list", { outputRoot })).find((t) => t.title === MOCK_TITLE).dir;
    await openReader(a.app);
    await a.app.page.keyboard.press("ArrowRight");
    await a.app.page.getByText(/^2 \/ \d+$/).waitFor();
    await a.app.page.mouse.move(400, 300);
    await a.app.page.mouse.move(410, 305);
    await a.app.page.getByRole("button", { name: "Закладка" }).click();
    await a.app.page.keyboard.press("Escape");
    await a.app.invoke("state_patch", { outputRoot, dir, patch: { tracked: { value: true, updated_at: Math.floor(Date.now() / 1000) } } });
    await until("прогресс и закладка в аккаунте A", async () => {
      const st = await a.app.invoke("state_get", { outputRoot, dir });
      return st.progress && Object.keys(st.bookmarks).length === 1;
    });
    await a.app.invoke("sync_now");
  });

  const b = await launchSignedIn({ launch, server }, { name: "pc-b", device: 2, srv: a.srv, email: a.email });

  await journal.step("ПК-B: «Моё» → «Не на этом ПК» показывает тайтл A", async () => {
    await until("тайтл A пришёл на B", async () => {
      await b.app.invoke("sync_now").catch(() => {});
      const root = await b.app.invoke("default_output_dir");
      return (await b.app.invoke("titles_without_dir", { outputRoot: root })).find((t) => t.title === MOCK_TITLE);
    });
    await b.app.page.reload();
    await go(b.app, /Моё/);
    await b.app.page.getByRole("tab", { name: /Не на этом ПК/ }).click();
    await b.app.page.getByRole("link", { name: new RegExp(MOCK_TITLE) }).first().click();
    await b.app.page.getByRole("heading", { level: 1, name: MOCK_TITLE }).waitFor();
  }, { app: b.app });

  await journal.step("ПК-B: где остановился, закладка, «Отслеживать» — из аккаунта", async () => {
    await b.app.page.getByText(/Остановились: гл\. \d+, стр\. 2/).waitFor();
    await b.app.page.getByRole("list", { name: "Закладки" }).getByText(/стр\. 2/).waitFor();
    // «Где лежит» по uid: полоса ПК-A (имя устройства — из dev-session).
    await b.app.page.getByRole("img", { name: /^pc-a: главы / }).waitFor({ timeout: 30_000 });
    const sw = b.app.page.getByRole("switch", { name: "Отслеживать новые главы" });
    if ((await sw.getAttribute("aria-checked")) !== "true") throw new Error("«Отслеживать» не пришло с A");
    await sw.click();
    await until("«Отслеживать» снято на B", async () => (await sw.getAttribute("aria-checked")) === "false");
    await b.app.invoke("sync_now");
  }, { app: b.app });

  await journal.step("ПК-A: снятое на B «Отслеживать» доехало", async () => {
    await until("tracked=false на A", async () => {
      await a.app.invoke("sync_now").catch(() => {});
      const st = await a.app.invoke("state_get", { outputRoot, dir });
      return st.tracked?.value === false;
    });
  }, { app: a.app });

  await journal.step("Без ошибок страницы", async () => {
    const errs = journal.apps.flatMap((x) => x.errors);
    if (errs.length) throw new Error(errs.map((e) => e.text).join("\n"));
  }, { app: b.app });
}
