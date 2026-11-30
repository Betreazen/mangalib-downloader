// S4 глазами на React-UI: экраны, которые S2 подключила к IPC S4. Каждый шаг
// стенда — скриншот в отчёте; проверки — по тексту на экране.
//   ПК = приложение (вход через dev-session), «Телефон» = device-sim с 60
//   главами того же тайтла и командой для ПК.
//   cargo build -p mangadl-server -p device-sim; node tools/e2e/build.mjs
//   node tools/e2e/run.mjs s4-screens --port 9224
import fs from "node:fs";
import os from "node:os";
import path from "node:path";

import { startServer } from "../lib/server.mjs";
import { deviceSim } from "../lib/device-sim.mjs";
import { go, waitShell, LIBRARY } from "../lib/flows.mjs";

const EMAIL = "s4-screens@e2e.local";
const UID = "u-ber";

async function api(url, token, p) {
  const r = await fetch(url + p, { headers: { authorization: `Bearer ${token}`, "x-mangadl-version": "99.0.0" } });
  if (!r.ok) throw new Error(`GET ${p}: ${r.status}`);
  return r.json();
}

function title(libRoot, chapters) {
  const dir = path.join(libRoot, "Library", "Берсерк");
  for (const n of chapters) {
    fs.mkdirSync(path.join(dir, `Глава ${n}`), { recursive: true });
    fs.writeFileSync(path.join(dir, `Глава ${n}`, "001.jpg"), "x");
  }
  fs.writeFileSync(
    path.join(dir, "manga.json"),
    JSON.stringify({ version: 1, uid: UID, title: "Берсерк", norm_title: "берсерк", sources: { mock: "e2e-1" }, cover_url: "" }),
  );
}

function seedHome({ server, userId, deviceId, token }) {
  const home = fs.mkdtempSync(path.join(os.tmpdir(), "mangadl-e2e-s4s-"));
  const accounts = path.join(home, "app-data", "accounts");
  fs.mkdirSync(path.join(accounts, userId), { recursive: true });
  fs.writeFileSync(path.join(accounts, "last.json"), JSON.stringify({ user_id: userId, server }));
  fs.writeFileSync(path.join(accounts, userId, "device_id"), deviceId);
  fs.writeFileSync(path.join(accounts, userId, "session"), token);
  title(path.join(home, "MangaDL"), [1, 2, 3]);
  return home;
}

const settingsTab = (app, name) =>
  app.page.getByRole("navigation", { name: "Подразделы настроек" }).getByText(name, { exact: true }).click();

export default async function s4Screens({ launch, journal }) {
  const srv = await startServer({ port: 8789 });
  const phoneLib = fs.mkdtempSync(path.join(os.tmpdir(), "mangadl-e2e-s4s-ph-"));
  let phone;
  try {
    const pcToken = await srv.devSession(EMAIL, "ПК (exe)");
    const phToken = await srv.devSession(EMAIL, "Телефон (сим)");
    const me = await api(srv.url, pcToken, "/v1/me");
    const pcId = (await api(srv.url, pcToken, "/v1/devices")).find((d) => d.current).id;
    title(phoneLib, Array.from({ length: 60 }, (_, i) => i + 1));
    phone = deviceSim({ server: srv.url, name: "Телефон (сим)", session: phToken, library: phoneLib });
    await phone.run("push-inventory");

    const home = seedHome({ server: srv.url, userId: me.id, deviceId: pcId, token: pcToken });
    const app = await launch({ home, env: { MANGADL_SERVER: srv.url } });

    await journal.step("Главная после входа", async () => {
      // Засеянный вход без ника — онбординг; ник ставим как launchSignedIn стенда.
      await app.invoke("set_nick", { nick: "s4pc" });
      await app.page.reload();
      await waitShell(app);
      await app.invoke("sync_now");
    });

    await journal.step("Настройки → Мои устройства", async () => {
      await go(app, "Настройки");
      await settingsTab(app, "Аккаунт и устройства");
      await app.waitText("Мои устройства");
      await app.waitText("Телефон (сим)");
      await app.page.getByRole("button", { name: "Выйти на нём" }).first().waitFor();
    });

    await journal.step("Настройки → Скачивание: правило автоскачки, трей", async () => {
      await settingsTab(app, "Скачивание");
      await app.page.getByRole("radiogroup", { name: "Новые главы отслеживаемых" }).waitFor();
    });

    await journal.step("Настройки → О программе: обновления", async () => {
      await settingsTab(app, "О программе");
      await app.waitText("О программе");
    });

    await journal.step("Моё: инвентарь на устройствах", async () => {
      await go(app, LIBRARY);
      await app.waitText("Берсерк");
    });

    await journal.step("Тайтл: «Где лежит» и «на этот ПК ▾»", async () => {
      await app.page.getByText("Берсерк", { exact: true }).first().click();
      await app.waitText("Где лежит");
      // exact: иначе первым найдётся скрытый <option> «на «Телефон (сим)»».
      await app.page.getByText("Телефон (сим)", { exact: true }).first().waitFor();
      const sel = app.page.locator("select").filter({ hasText: "на этот ПК" });
      await sel.first().waitFor();
      return { options: await sel.first().locator("option").allInnerTexts() };
    });

    await journal.step("Загрузки: задание «с телефона»", async () => {
      await phone.run("send", pcId, UID, "keys:1-2", "--title", "Берсерк", "--source", "mock", "--manga", "e2e-1");
      await app.invoke("sync_now");
      for (let i = 0; i < 20; i++) {
        if ((await app.invoke("remote_commands_pending")).length) break;
        await new Promise((r) => setTimeout(r, 500));
        await app.invoke("sync_now");
      }
      await app.page.getByRole("button", { name: /Загрузки|загруз/i }).first().click().catch(() => {});
      // Подпись задания с другого устройства: «с «Телефон (сим)»» (S2, UI-SPEC «Загрузки»).
      await app.page.getByText("с «Телефон (сим)»").first().waitFor({ timeout: 30_000 });
    });
  } finally {
    await phone?.close().catch(() => {});
    fs.rmSync(phoneLib, { recursive: true, force: true });
    await srv.close();
  }
}
