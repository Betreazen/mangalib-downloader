// S1: два «устройства» (два .exe) + локальный mangadl-server, вход без Google
// (admin dev-session). Проверяет IPC S1 вживую: вход восстановлен, импорт v2,
// state_patch → синк → state_get на другом устройстве, склейка тайтла с
// разными папками (общая пара mangalib:1), настройки и история.
//
//   cargo build -p mangadl-server         # target/debug/mangadl-server.exe
//   node tools/e2e/build.mjs              # exe с вшитым фронтом
//   node tools/e2e/run.mjs s1-sync --port 9221
import { spawn, execFileSync } from "node:child_process";
import crypto from "node:crypto";
import fs from "node:fs";
import os from "node:os";
import path from "node:path";

import { MANGADL_ROOT } from "../lib/app.mjs";

const PORT = 8787; // локальный сервер S1 (ORCHESTRATION.md)
const SERVER = `http://127.0.0.1:${PORT}`;
const SERVER_BIN = path.join(MANGADL_ROOT, "target/debug/mangadl-server.exe");

function serverEnv(dir) {
  return {
    ...process.env,
    MANGADL_DB: path.join(dir, "mangadl.db"),
    MANGADL_BIND: `127.0.0.1:${PORT}`,
    MANGADL_GOOGLE_CLIENT_IDS: "local-test",
    MANGADL_TOKEN_KEY: crypto.randomBytes(32).toString("base64"),
    MANGADL_DEV: "1",
    MANGADL_RATE_PER_MIN: "100000",
  };
}

async function waitHealth(timeoutMs = 20_000) {
  const until = Date.now() + timeoutMs;
  while (Date.now() < until) {
    try {
      const r = await fetch(`${SERVER}/v1/health`);
      if (r.ok) return;
    } catch {}
    await new Promise((r) => setTimeout(r, 300));
  }
  throw new Error("mangadl-server не поднялся на " + SERVER);
}

/** Дом экземпляра с уже выполненным входом: last.json + device_id + session. */
function seedHome({ userId, deviceId, token, titleDir }) {
  const home = fs.mkdtempSync(path.join(os.tmpdir(), "mangadl-e2e-s1-"));
  const accounts = path.join(home, "app-data", "accounts");
  fs.mkdirSync(path.join(accounts, userId), { recursive: true });
  fs.writeFileSync(path.join(accounts, "last.json"), JSON.stringify({ user_id: userId, server: SERVER }));
  fs.writeFileSync(path.join(accounts, userId, "device_id"), deviceId);
  fs.writeFileSync(path.join(accounts, userId, "session"), token);
  // Тайтл v2 без uid (uid выдаст приложение): разные папки, общая пара сайта.
  const dir = path.join(home, "MangaDL", "Library", titleDir);
  fs.mkdirSync(dir, { recursive: true });
  const meta = { version: 1, title: titleDir, norm_title: titleDir.toLowerCase(), sources: { mangalib: "1" } };
  fs.writeFileSync(path.join(dir, "manga.json"), JSON.stringify(meta));
  return home;
}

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
  throw new Error("синк не завершился за " + timeoutMs / 1000 + " с");
}

function assert(cond, msg) {
  if (!cond) throw new Error(msg);
}

export default async function ({ launch, journal }) {
  if (!fs.existsSync(SERVER_BIN)) throw new Error(`нет ${SERVER_BIN}: cargo build -p mangadl-server`);
  const srvDir = fs.mkdtempSync(path.join(os.tmpdir(), "mangadl-e2e-srv-"));
  const env = serverEnv(srvDir);
  const server = spawn(SERVER_BIN, ["serve"], { env, stdio: ["ignore", "ignore", "pipe"] });
  server.stderr.pipe(fs.createWriteStream(path.join(srvDir, "server.log")));
  try {
    await journal.step("Сервер на 127.0.0.1:8787", () => waitHealth());
    const [ta, tb] = await journal.step("Две dev-сессии одного пользователя", () =>
      ["pc-a", "pc-b"].map((d) =>
        execFileSync(SERVER_BIN, ["admin", "dev-session", "e2e@example.com", "--device", d], { env })
          .toString()
          .trim(),
      ),
    );
    const me = await journal.step("GET /v1/me", async () => {
      const r = await fetch(`${SERVER}/v1/me`, {
        headers: { authorization: `Bearer ${ta}`, "x-mangadl-version": "99.0.0" },
      });
      assert(r.ok, `me: ${r.status}`);
      return r.json();
    });

    const appEnv = { MANGADL_SERVER: SERVER };
    const a = await launch({
      home: seedHome({ userId: me.id, deviceId: "e2e-a", token: ta, titleDir: "BerserkA" }),
      env: appEnv,
    });
    const b = await launch({
      device: 2,
      home: seedHome({ userId: me.id, deviceId: "e2e-b", token: tb, titleDir: "BerserkB" }),
      env: appEnv,
    });

    await journal.step("A: вход восстановлен из сессии", async () => {
      const st = await a.invoke("auth_status");
      assert(st.signed_in && st.user?.id === me.id, "A не вошёл: " + JSON.stringify(st));
      assert(st.server === SERVER, "сервер: " + st.server);
    });

    await journal.step("A: импорт v2, прогресс, настройка, история → синк", async () => {
      await a.invoke("set_output_root", { outputRoot: a.outputRoot });
      const s = await a.invoke("import_v2_apply", { outputRoot: a.outputRoot, settings: null });
      assert(s.titles === 1, "импорт: " + JSON.stringify(s));
      const patch = { progress: { chapter: "1-5", page: 7, updated_at: 1 } };
      await a.invoke("state_patch", { outputRoot: a.outputRoot, dir: "BerserkA", patch });
      await a.invoke("settings_patch", { patch: { makeCbz: true, outputRoot: "игнор" } });
      await a.invoke("history_push", { kind: "search", key: "берсерк", value: { q: "берсерк" } });
      await syncDone(a);
    });

    await journal.step("B: импорт своего тайтла → склейка и чужой прогресс", async () => {
      await b.invoke("set_output_root", { outputRoot: b.outputRoot });
      await b.invoke("import_v2_apply", { outputRoot: b.outputRoot, settings: null });
      await syncDone(b);
      const st = await b.invoke("state_get", { outputRoot: b.outputRoot, dir: "BerserkB" });
      assert(st.progress?.chapter === "1-5" && st.progress?.page === 7, "прогресс A не дошёл: " + JSON.stringify(st));
      const metaB = JSON.parse(fs.readFileSync(path.join(b.outputRoot, "Library", "BerserkB", "manga.json")));
      const metaA = JSON.parse(fs.readFileSync(path.join(a.outputRoot, "Library", "BerserkA", "manga.json")));
      assert(metaA.uid && metaB.uid === metaA.uid, `uid не склеен: A=${metaA.uid} B=${metaB.uid}`);
    });

    await journal.step("B: настройки и история из аккаунта", async () => {
      const set = await b.invoke("settings_get");
      assert(set.makeCbz === true && !("outputRoot" in set), "настройки: " + JSON.stringify(set));
      const hist = await b.invoke("history_list", { kind: "search" });
      assert(hist.some((h) => h.key === "берсерк"), "история: " + JSON.stringify(hist));
    });

    await journal.step("A: закладка удалена — не возвращается с B", async () => {
      const bm = { bookmarks: { "1-5:3": { chapter: "1-5", page: 3, note: "", updated_at: 1 } } };
      await a.invoke("state_patch", { outputRoot: a.outputRoot, dir: "BerserkA", patch: bm });
      await syncDone(a);
      await syncDone(b);
      await b.invoke("remove_bookmark", { outputRoot: b.outputRoot, dir: "BerserkB", key: "1-5:3" });
      await syncDone(b);
      await syncDone(a);
      const st = await a.invoke("state_get", { outputRoot: a.outputRoot, dir: "BerserkA" });
      assert(Object.keys(st.bookmarks).length === 0, "закладка вернулась: " + JSON.stringify(st.bookmarks));
    });

    await journal.step("Без входа команды S1 отвечают not_signed_in", async () => {
      let msg = "";
      try {
        await a.invoke("auth_logout", { force: true });
        await a.invoke("settings_get");
      } catch (e) {
        msg = String(e?.message ?? e);
      }
      assert(msg.includes("not_signed_in"), "ожидался not_signed_in: " + msg);
      const st = await a.invoke("auth_status");
      assert(!st.signed_in, "после выхода всё ещё вошёл");
      assert(!fs.existsSync(path.join(a.home, "app-data", "accounts", me.id)), "папка аккаунта не удалена");
      assert(fs.existsSync(path.join(a.outputRoot, "Library", "BerserkA", "manga.json")), "Library/ задета");
    });
  } finally {
    server.kill();
  }
}
