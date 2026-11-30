// S2 на настоящем IPC S1 + локальном mangadl-server: онбординг после входа
// (вход Google заменён dev-session, ника ещё нет) и синк настройки на второе
// устройство того же пользователя.
//   cargo build -p mangadl-server && node tools/e2e/build.mjs
//   node tools/e2e/run.mjs s2-onboarding --port 9222
import { launchSignedIn } from "../lib/flows.mjs";

/** Синк до конца: sync_now и ждать, пока outbox пуст и last_sync сдвинулся. */
async function syncDone(app, timeoutMs = 30_000) {
  const before = (await app.invoke("auth_status")).last_sync ?? 0;
  await app.invoke("sync_now");
  const until = Date.now() + timeoutMs;
  while (Date.now() < until) {
    const st = await app.invoke("auth_status");
    if (st.pending === 0 && (st.last_sync ?? 0) > before) return st;
    await new Promise((r) => setTimeout(r, 400));
  }
  throw new Error(`синк не завершился за ${timeoutMs / 1000} с`);
}

export default async function s2Onboarding({ launch, server, journal, live }) {
  if (live) throw new Error("s2-onboarding рассчитан на mock-режим (без --live)");
  const a = await launchSignedIn({ launch, server }, { name: "pc-a", nick: null });
  const p = a.app.page;

  await journal.step("Без ника — онбординг, шаг «Ник и 18+»", async () => {
    await p.getByRole("heading", { name: "Как тебя подписывать?" }).waitFor({ timeout: 30_000 });
    const st = await a.app.invoke("auth_status");
    if (!st.signed_in || st.nick) throw new Error(`ждали вход без ника: ${JSON.stringify(st)}`);
  });

  await journal.step("Ник проверяется на лету (nick_check), 18+ по умолчанию скрыто", async () => {
    await p.getByLabel("Ник").fill("e2e_s2");
    await p.getByText(/свободен/).waitFor();
    const hide = p.getByRole("radio", { name: /Скрывать 18\+/ });
    if ((await hide.getAttribute("aria-checked")) !== "true") throw new Error("18+ не скрыто по умолчанию");
    await p.getByRole("button", { name: "Дальше" }).click();
  });

  await journal.step("Папка и тема → Готово → Главная с туром", async () => {
    await p.getByRole("heading", { name: "Последние штрихи" }).waitFor();
    await p.getByText(/Свободно \d+ ГБ/).waitFor(); // disk_free (S2-07)
    await p.getByRole("button", { name: "Готово" }).click();
    await p.getByRole("heading", { level: 1, name: "Главная" }).waitFor();
    await p.getByRole("dialog", { name: /Подсказка 1 из 3/ }).getByRole("button", { name: "Пропустить" }).click();
    const st = await a.app.invoke("auth_status");
    if (st.nick !== "e2e_s2") throw new Error(`ник ${st.nick}`);
  });

  await journal.step("Тема «Бумага» в Настройках → синк", async () => {
    await p.getByRole("complementary").getByRole("link", { name: /ПК ·/ }).click();
    await p.getByRole("radiogroup", { name: "Тема" }).getByRole("radio", { name: "Бумага" }).click();
    await p.waitForFunction(() => document.documentElement.dataset.theme === "light");
    return syncDone(a.app);
  });

  const b = await launchSignedIn({ launch, server }, { name: "pc-b", device: 2, srv: a.srv, email: a.email, nick: null });
  await journal.step(
    "Второе устройство того же пользователя: тема пришла синком с сервера",
    async () => {
      await syncDone(b.app);
      await b.app.page.reload();
      await b.app.page.getByRole("heading", { level: 1, name: "Главная" }).waitFor({ timeout: 30_000 });
      await b.app.page.waitForFunction(() => document.documentElement.dataset.theme === "light", null, { timeout: 15_000 });
      const st = await b.app.invoke("auth_status");
      if (st.nick !== "e2e_s2") throw new Error(`ник на B: ${st.nick}`);
    },
    { app: b.app },
  );

  await journal.step("Без ошибок страницы", async () => {
    const errs = journal.apps.flatMap((x) => x.errors);
    if (errs.length) throw new Error(errs.map((e) => e.text).join("\n"));
  }, { app: b.app });
}
