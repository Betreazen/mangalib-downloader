// S4 сквозняком без GUI (спека §11.3, сценарии 1–3 и 6 из §11.5): сервер +
// два device-sim («ПК» и «Телефон») одного пользователя.
//   1) ПК публикует инвентарь → телефон видит «гл. 1–2»;
//   2) телефон шлёт команду ПК, ПК в serve её принимает и «качает» → done;
//   3) у телефона статус done и новые главы ПК в инвентаре;
//   4) admin revoke ПК → его главы пропадают у телефона.
// node tools/s4/remote-sim.mjs   (нужны cargo build -p mangadl-server -p device-sim)
import fs from "node:fs";
import os from "node:os";
import path from "node:path";
import { startServer } from "../e2e/lib/server.mjs";
import { deviceSim } from "../e2e/lib/device-sim.mjs";

const ok = (cond, msg) => {
  if (!cond) throw new Error(msg);
  console.log(`✔ ${msg.split(":")[0]}`);
};

function title(lib, dir, uid, chapters) {
  const t = path.join(lib, dir);
  for (const ch of chapters) {
    fs.mkdirSync(path.join(t, ch), { recursive: true });
    fs.writeFileSync(path.join(t, ch, "001.jpg"), "x");
  }
  fs.writeFileSync(
    path.join(t, "manga.json"),
    JSON.stringify({ version: 1, uid, title: dir, norm_title: dir, sources: { mock: "1" }, cover_url: "" }),
  );
}

const srv = await startServer({ port: 8789 });
const email = "s4@e2e.local";
const pcLib = fs.mkdtempSync(path.join(os.tmpdir(), "mangadl-s4-pc-"));
const pc = deviceSim({ server: srv.url, name: "ПК (сим)", library: pcLib, session: await srv.devSession(email, "ПК (сим)") });
const phone = deviceSim({ server: srv.url, name: "Телефон (сим)", session: await srv.devSession(email, "Телефон (сим)") });
let failed = null;
let pcClosed = false; // второй close() у lib/device-sim.mjs на Windows висит (exitCode после kill — null)
try {
  title(path.join(pcLib, "Library"), "Берсерк", "u-ber", ["Глава 1", "Глава 2"]);
  const pub = await pc.run("push-inventory");
  ok(pub.published === 1, `инвентарь ПК опубликован: ${JSON.stringify(pub)}`);

  const pcId = (await pc.run("status")).device_id;
  let st = await phone.run("status");
  const ber = st.inventory["u-ber"] ?? [];
  ok(ber.some((e) => e.device_id === pcId && e.label === "гл. 1–2"), `телефон видит главы ПК: ${JSON.stringify(ber)}`);

  const { id } = await phone.run("send", pcId, "u-new", "keys:-5,-6", "--title", "Новый тайтл");
  pc.serve("--exec", "fake", "--interval", "1");
  await pc.waitEvent((e) => e.event === "command" && e.id === id && e.state === "done", 30_000);
  ok(true, "ПК принял и выполнил команду телефона");

  const deadline = Date.now() + 15_000;
  for (;;) {
    st = await phone.run("status");
    const sent = st.sent.find((s) => s.id === id);
    if (sent?.status?.state === "done" && st.inventory["u-new"]) break;
    if (Date.now() > deadline) throw new Error(`телефон не увидел итог: ${JSON.stringify({ sent, inv: st.inventory })}`);
    await new Promise((r) => setTimeout(r, 1000));
  }
  const sent = st.sent.find((s) => s.id === id);
  ok(sent.status.done === 2, `статус у отправителя: ${JSON.stringify(sent.status)}`);
  ok(st.inventory["u-new"].some((e) => e.label === "гл. 5–6"), `новые главы ПК видны: ${JSON.stringify(st.inventory["u-new"])}`);

  await pc.close({ keep: true });
  pcClosed = true;
  await srv.admin("revoke", pcId);
  st = await phone.run("status");
  ok(!Object.values(st.inventory).flat().some((e) => e.device_id === pcId), `главы отозванного ПК пропали: ${JSON.stringify(st.inventory)}`);
  ok(!st.devices.some((d) => d.id === pcId && d.current), "ПК больше не текущий");
  console.log("\nOK: инвентарь, удалённая команда, статус, отзыв");
} catch (e) {
  failed = e;
  console.error(`✘ ${e.message}\n  лог сервера: ${path.join(srv.dir, "server.log")}`);
} finally {
  if (!pcClosed) await pc.close().catch(() => {});
  await phone.close().catch(() => {});
  fs.rmSync(pcLib, { recursive: true, force: true });
  await srv.close({ keep: !!failed });
}
process.exit(failed ? 1 : 0);
