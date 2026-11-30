// Контракт запуска device-sim (S4 § 11.3) на заглушке: разовые команды → JSON,
// login-dev запоминает сессию, serve копит события построчно, close гасит процесс.
import assert from "node:assert/strict";
import fs from "node:fs";
import { test } from "node:test";
import { deviceSim } from "../lib/device-sim.mjs";

const bin = new URL("./fake-device-sim.mjs", import.meta.url).pathname.replace(/^\/(\w:)/, "$1");

test("device-sim: команды, сессия, serve, уборка", async () => {
  const sim = deviceSim({ server: "http://127.0.0.1:8790", name: "Телефон (сим)", bin });
  assert.equal((await sim.run("login-dev")).session, "s-123");
  const st = await sim.run("status");
  assert.equal(st.session, "s-123", "сессия из login-dev передаётся дальше");
  assert.equal(st.name, "Телефон (сим)");
  await assert.rejects(sim.run("bogus"), /неизвестная команда/);
  sim.serve();
  const e = await sim.waitEvent((x) => x.event === "command" && x.id >= 2, 5000);
  assert.equal(e.state, "done");
  await sim.close();
  await sim.close(); // идемпотентно: второй вызов не висит (S4-03)
  assert.equal(fs.existsSync(sim.library), false, "папка «диска» удалена");
});
