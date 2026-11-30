// Запуск device-sim (S4 § 11.3) как «второго устройства» без GUI.
// Сам бинарь пишет S4 поверх клиента синка S1. Здесь — контракт запуска:
//
//   device-sim --server <url> --name <имя> --library <папка> [--session <токен>]
//              <команда> [аргументы…]
//
// - разовые команды (login-dev, push-inventory, send, status) печатают в
//   stdout ОДИН JSON и выходят с кодом 0; ошибка — код ≠ 0, текст в stderr;
// - `serve` работает до kill и пишет по строке JSON на событие в stdout
//   (`{"event":"command","id":…,"state":…}` и т.п.) — стенд собирает их в `events`.
//
// Если S4 решит иначе — правится только этот файл.
import { spawn, execFile, execFileSync } from "node:child_process";
import fs from "node:fs";
import os from "node:os";
import path from "node:path";
import { MANGADL_ROOT } from "./app.mjs";

export const DEFAULT_SIM_BIN = path.join(MANGADL_ROOT, "target/debug/device-sim.exe");

// Заглушки для тестов стенда (.mjs) запускаются через node.
const cmdFor = (bin, args) => (bin.endsWith(".mjs") ? [process.execPath, [bin, ...args]] : [bin, args]);

/**
 * @param {object} o
 * @param {string} o.server   адрес локального mangadl-server
 * @param {string} [o.name]   имя устройства («Телефон (сим)»)
 * @param {string} [o.bin]    бинарь (env MANGADL_E2E_DEVICE_SIM или target/debug)
 * @param {string} [o.library] папка «диска» устройства (по умолчанию новая во %TEMP%)
 * @param {string} [o.session] токен сессии; без него — сначала `login-dev`
 */
export function deviceSim({
  server,
  name = "Телефон (сим)",
  bin = process.env.MANGADL_E2E_DEVICE_SIM ?? DEFAULT_SIM_BIN,
  library = fs.mkdtempSync(path.join(os.tmpdir(), "mangadl-e2e-sim-")),
  session,
}) {
  if (!server) throw new Error("device-sim: нужен server");
  if (!fs.existsSync(bin)) throw new Error(`нет device-sim: ${bin} (пишет S4, § 11.3)`);
  const base = () => ["--server", server, "--name", name, "--library", library, ...(session ? ["--session", session] : [])];
  let serveProc = null;
  let closed = null; // промис первого close()
  const events = [];

  return {
    library,
    events,
    /** Разовая команда → разобранный JSON из stdout. */
    run(command, ...args) {
      const [file, argv] = cmdFor(bin, [...base(), command, ...args]);
      return new Promise((ok, fail) => {
        execFile(file, argv, { timeout: 60_000 }, (err, stdout, stderr) => {
          if (err) return fail(new Error(`device-sim ${command}: ${stderr || err.message}`));
          try {
            const out = JSON.parse(stdout);
            if (command === "login-dev" && out.session) session = out.session;
            ok(out);
          } catch {
            fail(new Error(`device-sim ${command}: не JSON в stdout: ${stdout.slice(0, 200)}`));
          }
        });
      });
    },
    /** Фоновый `serve [флаги]`: события копятся в `events`. */
    serve(...args) {
      if (serveProc) throw new Error("device-sim serve уже запущен");
      const [file, argv] = cmdFor(bin, [...base(), "serve", ...args]);
      serveProc = spawn(file, argv, { stdio: ["ignore", "pipe", "pipe"] });
      let buf = "";
      serveProc.stdout.on("data", (d) => {
        buf += d;
        for (let i; (i = buf.indexOf("\n")) >= 0; buf = buf.slice(i + 1)) {
          const line = buf.slice(0, i).trim();
          if (line) events.push(safeJson(line));
        }
      });
    },
    /** Дождаться события, подходящего под предикат. */
    async waitEvent(pred, timeoutMs = 30_000) {
      const deadline = Date.now() + timeoutMs;
      while (Date.now() < deadline) {
        const e = events.find(pred);
        if (e) return e;
        await new Promise((r) => setTimeout(r, 200));
      }
      throw new Error(`device-sim: событие не пришло за ${timeoutMs} мс`);
    },
    /**
     * Идемпотентно (S4-03: второй close() висел — у убитого процесса exitCode
     * ещё null, а 'exit' уже прошёл). Ждём выхода с таймаутом, затем
     * taskkill /T /F по дереву.
     */
    async close({ keep = false } = {}) {
      if (closed) return closed;
      closed = (async () => {
        const p = serveProc;
        if (p && p.exitCode === null && p.signalCode === null) {
          const exited = new Promise((r) => p.once("exit", r));
          p.kill();
          const ok = await Promise.race([exited.then(() => true), sleep(5000).then(() => false)]);
          if (!ok && process.platform === "win32") {
            try {
              execFileSync("taskkill", ["/PID", String(p.pid), "/T", "/F"], { stdio: "ignore" });
            } catch {
              /* уже вышел */
            }
            await Promise.race([exited, sleep(5000)]);
          }
        }
        if (!keep) fs.rmSync(library, { recursive: true, force: true });
      })();
      return closed;
    },
  };
}

const sleep = (ms) => new Promise((r) => setTimeout(r, ms));

const safeJson = (line) => {
  try {
    return JSON.parse(line);
  } catch {
    return { raw: line };
  }
};
