// Локальный mangadl-server (S1) для сценариев: временная БД, свой порт,
// dev-сессии без Google. Клиенту адрес передаётся как
// launch({ env: { MANGADL_SERVER: srv.url } }).
import { execFile, spawn } from "node:child_process";
import crypto from "node:crypto";
import fs from "node:fs";
import net from "node:net";
import os from "node:os";
import path from "node:path";
import { MANGADL_ROOT } from "./app.mjs";

export const DEFAULT_SERVER_BIN = path.join(MANGADL_ROOT, "target/debug/mangadl-server.exe");
/** Тестовый client_id: id_token настоящего Google сюда не подойдёт, вход — dev-сессиями. */
export const E2E_CLIENT_ID = "mangadl-e2e-client";

/** Порт свободен на 127.0.0.1? Иначе понятная ошибка, а не чужой сервер. */
function assertPortFree(port) {
  return new Promise((ok, fail) => {
    const probe = net.createServer();
    probe.once("error", (e) =>
      fail(e.code === "EADDRINUSE" ? new Error(`порт ${port} занят — другой mangadl-server? (свой порт сессии — ORCHESTRATION.md)`) : e),
    );
    probe.listen(port, "127.0.0.1", () => probe.close(ok));
  });
}

/**
 * @param {object} o
 * @param {number} [o.port]  S5 — 8790 (ORCHESTRATION.md); у каждой сессии свой
 * @param {string} [o.bin]   env MANGADL_E2E_SERVER или target/debug/mangadl-server.exe
 * @param {string} [o.dir]   папка с БД (по умолчанию новая во %TEMP%)
 * @param {object} [o.env]   доп. ENV сервера (MANGADL_MIN_CLIENT и т.п.)
 * → { url, dir, devSession(email, device) → token, admin(...args), close({ keep }) }
 */
export async function startServer({
  port = 8790,
  bin = process.env.MANGADL_E2E_SERVER ?? DEFAULT_SERVER_BIN,
  dir = fs.mkdtempSync(path.join(os.tmpdir(), "mangadl-e2e-srv-")),
  env = {},
} = {}) {
  if (!fs.existsSync(bin)) throw new Error(`нет ${bin}: cargo build -p mangadl-server`);
  // Порт занят чужим сервером — иначе свой падает на bind, а /v1/health
  // отвечает чужой, и сценарий молча работает с чужой БД (S3).
  await assertPortFree(port).catch((e) => {
    fs.rmSync(dir, { recursive: true, force: true });
    throw e;
  });
  const srvEnv = {
    ...process.env,
    MANGADL_DB: path.join(dir, "server.db"),
    MANGADL_BIND: `127.0.0.1:${port}`,
    MANGADL_GOOGLE_CLIENT_IDS: E2E_CLIENT_ID,
    MANGADL_TOKEN_KEY: crypto.randomBytes(32).toString("base64"),
    MANGADL_DEV: "1", // admin dev-session
    MANGADL_RATE_PER_MIN: "100000", // сценарии быстрее человека
    ...env,
  };
  const log = fs.createWriteStream(path.join(dir, "server.log"));
  const proc = spawn(bin, ["serve"], { env: srvEnv, stdio: ["ignore", "pipe", "pipe"] });
  proc.stdout.pipe(log);
  proc.stderr.pipe(log);
  const url = `http://127.0.0.1:${port}`;

  const deadline = Date.now() + 30_000;
  for (;;) {
    if (proc.exitCode !== null) throw new Error(`сервер вышел с кодом ${proc.exitCode}, лог: ${path.join(dir, "server.log")}`);
    try {
      // Ответ засчитываем, только если наш процесс жив (не упал на bind).
      if ((await fetch(`${url}/v1/health`)).ok && proc.exitCode === null) break;
    } catch {
      /* ещё не слушает */
    }
    if (Date.now() > deadline) {
      proc.kill();
      throw new Error(`сервер не поднялся на ${url} за 30 с`);
    }
    await new Promise((r) => setTimeout(r, 200));
  }

  const admin = (...args) =>
    new Promise((ok, fail) =>
      execFile(bin, ["admin", ...args], { env: srvEnv }, (err, stdout, stderr) =>
        err ? fail(new Error(`admin ${args.join(" ")}: ${stderr || err.message}`)) : ok(stdout.trim()),
      ),
    );

  return {
    url,
    dir,
    admin,
    /** Сессия без Google (`admin dev-session`): допуск email + токен. */
    async devSession(email, device = "e2e") {
      await admin("allow", email);
      return admin("dev-session", email, "--device", device);
    },
    async close({ keep = false } = {}) {
      if (proc.exitCode === null) {
        const exited = new Promise((r) => proc.once("exit", r));
        proc.kill();
        await exited;
      }
      if (!keep) fs.rmSync(dir, { recursive: true, force: true });
    },
  };
}
