// Запуск MangaDL на эмуляторе AVD под стендом (спека S5 § 10.1): тот же
// connectOverCDP и тот же класс App, что для .exe. Трогаем ТОЛЬКО эмуляторы
// (серийник `emulator-*`): подключённые настоящие телефоны не задеваются.
import { execFileSync, spawn } from "node:child_process";
import fs from "node:fs";
import path from "node:path";
import { _android } from "playwright-core";
import { App, MANGADL_ROOT } from "./app.mjs";

export const PKG = "dev.mangadl.app";
/** Копия APK для стенда (кладёт build-android.mjs). */
export const DEFAULT_APK = path.join(MANGADL_ROOT, "target/e2e/mangadl-x86_64.apk");
const SDK = process.env.ANDROID_HOME ?? path.join(process.env.LOCALAPPDATA ?? "", "Android/Sdk");
const ADB = path.join(SDK, "platform-tools/adb.exe");
const EMULATOR = path.join(SDK, "emulator/emulator.exe");
const sleep = (ms) => new Promise((r) => setTimeout(r, ms));

const adb = (serial, ...args) =>
  execFileSync(ADB, serial ? ["-s", serial, ...args] : args, { encoding: "utf8", timeout: 120_000 }).trim();

async function until(what, fn, timeoutMs, stepMs = 1000) {
  const deadline = Date.now() + timeoutMs;
  for (;;) {
    const v = await fn().catch(() => null);
    if (v) return v;
    if (Date.now() > deadline) throw new Error(`${what}: не дождался за ${timeoutMs / 1000} с`);
    await sleep(stepMs);
  }
}

const emulators = () =>
  adb(null, "devices")
    .split("\n")
    .map((l) => l.trim().split(/\s+/))
    .filter(([s, st]) => s?.startsWith("emulator-") && st === "device")
    .map(([s]) => s);

/**
 * Эмулятор: уже запущенный (не гасим его в конце) или свой без окна.
 * → { serial, owned }
 */
export async function ensureEmulator({ avd = "mangadl", serial } = {}) {
  if (serial && !serial.startsWith("emulator-")) {
    throw new Error(`стенд работает только с эмуляторами, не с ${serial}`);
  }
  const running = emulators();
  if (serial ? running.includes(serial) : running.length) return { serial: serial ?? running[0], owned: false };

  const before = new Set(running);
  const proc = spawn(EMULATOR, ["-avd", avd, "-no-window", "-no-snapshot-save", "-no-boot-anim", "-no-audio"], {
    detached: true,
    stdio: "ignore",
  });
  proc.unref();
  const s = await until("эмулятор появился в adb", async () => emulators().find((x) => !before.has(x)), 180_000);
  await until("эмулятор загрузился", async () => adb(s, "shell", "getprop", "sys.boot_completed") === "1", 300_000);
  return { serial: s, owned: true };
}

/**
 * @param {object} o
 * @param {number} o.cdpPort  номер «устройства» в отчёте (S5: 9325); forward делает Playwright
 * @param {string} [o.apk]    APK для установки; null — не ставить (уже стоит)
 * @param {string} [o.mockUrl] mock-сайт на ПК (http://127.0.0.1:PORT) → adb reverse
 * @param {object} [o.env]    доп. переменные в e2e.env
 * @param {string} [o.avd]    имя AVD (mangadl)
 * @param {string} [o.serial] конкретный эмулятор (emulator-5554)
 */
export async function launchAndroidApp({ cdpPort, apk = DEFAULT_APK, mockUrl, env = {}, avd, serial }) {
  const emu = await ensureEmulator({ avd, serial });
  const s = emu.serial;
  if (apk) {
    if (!fs.existsSync(apk)) throw new Error(`нет APK ${apk}\nсобери: node tools/e2e/build-android.mjs`);
    adb(s, "install", "-r", apk);
  }
  adb(s, "shell", "am", "force-stop", PKG);
  adb(s, "shell", "pm", "clear", PKG); // чистые данные приложения на каждый прогон

  const vars = { ...env };
  if (mockUrl) {
    const port = new URL(mockUrl).port;
    adb(s, "reverse", `tcp:${port}`, `tcp:${port}`); // 127.0.0.1:port в эмуляторе = mock на ПК
    vars.MANGADL_E2E_MOCK = mockUrl;
  }
  const text = Object.entries(vars)
    .map(([k, v]) => `${k}=${v}`)
    .join("\n");
  // run-as работает в debug-APK; cwd = dataDir приложения = Tauri app_data_dir.
  // adb склеивает аргументы в строку для sh устройства: без кавычек `>` уходит
  // во внешнюю оболочку (cwd /, read-only), а не внутрь run-as.
  execFileSync(ADB, ["-s", s, "shell", `run-as ${PKG} sh -c 'cat > e2e.env'`], { input: text + "\n" });

  adb(s, "shell", "monkey", "-p", PKG, "-c", "android.intent.category.LAUNCHER", "1");
  // connectOverCDP с Android WebView не работает («Browser context management
  // is not supported») — берём родной _android Playwright: он сам находит
  // webview_devtools_remote_<pid> и делает adb forward.
  // omitDriverInstall: иначе Playwright ставит свой драйвер-APK на КАЖДОЕ
  // подключённое устройство, включая настоящие телефоны. Нам нужен только WebView.
  const device = (await _android.devices({ omitDriverInstall: true })).find((d) => d.serial() === s);
  if (!device) throw new Error(`Playwright не видит ${s} через adb`);

  const shutdown = async () => {
    await device.close().catch(() => {});
    for (const cmd of [
      ["shell", "am", "force-stop", PKG],
      ["reverse", "--remove-all"],
    ]) {
      try {
        adb(s, ...cmd);
      } catch {
        /* уже снято */
      }
    }
    if (emu.owned) {
      try {
        adb(s, "emu", "kill");
      } catch {
        /* уже погас */
      }
    }
  };
  try {
    const webview = await device.webView({ pkg: PKG }, { timeout: 60_000 });
    const page = await webview.page();
    const app = new App({ browser: null, page, home: null, cdpPort, platform: "android", shutdown });
    app.serial = s;
    return app;
  } catch (e) {
    await shutdown();
    throw e;
  }
}
