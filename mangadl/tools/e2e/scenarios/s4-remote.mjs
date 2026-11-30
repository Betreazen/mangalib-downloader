// S4 на настоящем .exe: «ПК» = приложение (IPC S4), «телефон» = device-sim,
// сервер — локальный mangadl-server на 8789. Вход без Google (dev-session).
//   1) library_list → инвентарь ПК виден телефону;
//   2) телефон шлёт команду → у приложения remote_commands_pending;
//   3) remote_command_report(done) → у телефона статус done;
//   4) devices_list / inventory_title / автоскачка — формы IPC;
//   5) device_revoke(телефон) → сессия телефона отозвана.
//
//   cargo build -p mangadl-server -p device-sim
//   node tools/e2e/build.mjs
//   node tools/e2e/run.mjs s4-remote --port 9224
import fs from "node:fs";
import os from "node:os";
import path from "node:path";

import { startServer } from "../lib/server.mjs";
import { deviceSim } from "../lib/device-sim.mjs";

const EMAIL = "s4-exe@e2e.local";

async function api(url, token, p, method = "GET") {
  const r = await fetch(url + p, { method, headers: { authorization: `Bearer ${token}`, "x-mangadl-version": "99.0.0" } });
  if (!r.ok) throw new Error(`${method} ${p}: ${r.status}`);
  return r.status === 204 ? null : r.json();
}

/** Дом «ПК» с выполненным входом (как s1-sync.mjs) и тайтлом с uid на диске. */
function seedHome({ server, userId, deviceId, token }) {
  const home = fs.mkdtempSync(path.join(os.tmpdir(), "mangadl-e2e-s4-"));
  const accounts = path.join(home, "app-data", "accounts");
  fs.mkdirSync(path.join(accounts, userId), { recursive: true });
  fs.writeFileSync(path.join(accounts, "last.json"), JSON.stringify({ user_id: userId, server }));
  fs.writeFileSync(path.join(accounts, userId, "device_id"), deviceId);
  fs.writeFileSync(path.join(accounts, userId, "session"), token);
  const dir = path.join(home, "MangaDL", "Library", "Берсерк");
  fs.mkdirSync(path.join(dir, "Глава 1"), { recursive: true });
  fs.writeFileSync(path.join(dir, "Глава 1", "001.jpg"), "x");
  fs.writeFileSync(
    path.join(dir, "manga.json"),
    JSON.stringify({ version: 1, uid: "u-ber", title: "Берсерк", norm_title: "берсерк", sources: { mock: "e2e-1" }, cover_url: "" }),
  );
  return home;
}

async function until(fn, what, ms = 30_000) {
  const end = Date.now() + ms;
  for (;;) {
    const v = await fn();
    if (v) return v;
    if (Date.now() > end) throw new Error(`не дождались: ${what}`);
    await new Promise((r) => setTimeout(r, 1000));
  }
}

export default async function s4Remote({ launch, journal }) {
  const srv = await startServer({ port: 8789 });
  let phone;
  try {
    const pcToken = await srv.devSession(EMAIL, "ПК (exe)");
    const phToken = await srv.devSession(EMAIL, "Телефон (сим)");
    const me = await api(srv.url, pcToken, "/v1/me");
    const pcId = (await api(srv.url, pcToken, "/v1/devices")).find((d) => d.current).id;
    const phId = (await api(srv.url, phToken, "/v1/devices")).find((d) => d.current).id;
    const home = seedHome({ server: srv.url, userId: me.id, deviceId: pcId, token: pcToken });
    const app = await launch({ home, env: { MANGADL_SERVER: srv.url } });
    phone = deviceSim({ server: srv.url, name: "Телефон (сим)", session: phToken });
    const outputRoot = path.join(home, "MangaDL");

    await journal.step("Вход восстановлен", async () => {
      const st = await app.invoke("auth_status");
      if (!st.signed_in) throw new Error(JSON.stringify(st));
      await app.invoke("set_output_root", { outputRoot });
    });

    await journal.step("library_list → инвентарь ПК у телефона", async () => {
      await app.invoke("library_list", { outputRoot });
      const inv = await until(async () => {
        await app.invoke("sync_now");
        const st = await phone.run("status");
        return (st.inventory["u-ber"] ?? []).find((e) => e.device_id === pcId);
      }, "инвентарь ПК");
      if (inv.label !== "гл. 1") throw new Error(JSON.stringify(inv));
      const mine = await app.invoke("inventory_title", { uid: "u-ber" });
      if (!mine.some((e) => e.this_device && e.keys.includes("-1"))) throw new Error(JSON.stringify(mine));
      return inv;
    });

    const { id } = await journal.step("Телефон → команда ПК", () =>
      phone.run("send", pcId, "u-ber", "keys:1-2", "--title", "Берсерк", "--source", "mock", "--manga", "e2e-1"),
    );

    // React-фронт (S2) сам ловит remote://command и ставит задание в очередь,
    // тогда в pending его уже нет, а у телефона появляется статус от ПК.
    const statusAtPhone = async () => (await phone.run("status")).sent.find((x) => x.id === id)?.status ?? null;
    const taken = await journal.step("Приложение приняло команду", async () =>
      until(async () => {
        await app.invoke("sync_now");
        const p = await app.invoke("remote_commands_pending");
        const mine = p.find((c) => c.id === id && c.command.select.kind === "keys");
        if (mine) return { via: "pending" };
        const st = await statusAtPhone();
        return st && { via: "фронт", state: st.state };
      }, "команда у приложения"),
    );

    await journal.step("Итог → у телефона финальный статус", async () => {
      if (taken.via === "pending") {
        await app.invoke("remote_command_report", { id, report: { state: "done", done: 1 } });
      }
      return until(async () => {
        await app.invoke("sync_now");
        const st = await statusAtPhone();
        return ["done", "failed"].includes(st?.state) && st;
      }, "done/failed у отправителя").then((st) => {
        if (st.state !== "done") throw new Error(`ждали done: ${JSON.stringify(st)}`);
        return st;
      });
    });

    if (taken.via === "фронт") {
      await journal.step("Фронт реально докачал главу 2 (том 1)", async () => {
        const lib = path.join(outputRoot, "Library", "Берсерк");
        const dirs = await until(async () => {
          const d = fs.readdirSync(lib).filter((x) => x !== "manga.json");
          return d.length >= 2 && d;
        }, "папка главы 2");
        return { dirs };
      });
    }

    await journal.step("Формы IPC: устройства и автоскачка", async () => {
      const devs = await app.invoke("devices_list");
      const pc = devs.find((d) => d.this_device);
      if (pc?.id !== pcId || pc.chapters < 1 || !devs.some((d) => d.id === phId)) throw new Error(JSON.stringify(devs));
      if ((await app.invoke("autodl_rule_get")) !== "all") throw new Error("правило по умолчанию не all");
      await app.invoke("autodl_rule_set", { mode: "selected" });
      await app.invoke("autodl_title_set", { uid: "u-ber", on: false });
      if ((await app.invoke("autodl_title_get", { uid: "u-ber" })) !== false) throw new Error("галочка не записалась");
      if ((await app.invoke("remote_commands_sent", {})).length !== 0) throw new Error("у ПК нет своих команд");
      return { devices: devs.length };
    });

    await journal.step("«Выйти на нём» → сессия телефона отозвана", async () => {
      await app.invoke("device_revoke", { id: phId });
      const r = await fetch(srv.url + "/v1/me", { headers: { authorization: `Bearer ${phToken}`, "x-mangadl-version": "99.0.0" } });
      if (r.status !== 401) throw new Error(`телефон ещё в аккаунте: ${r.status}`);
    });
  } finally {
    await phone?.close().catch(() => {});
    await srv.close();
  }
}
