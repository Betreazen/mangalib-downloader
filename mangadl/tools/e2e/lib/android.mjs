// Запуск MangaDL на эмуляторе AVD под стендом (спека S5 § 10.1): тот же
// connectOverCDP и тот же класс App, что для .exe. Трогаем ТОЛЬКО эмуляторы
// (серийник `emulator-*`): подключённые настоящие телефоны не задеваются.
import { execFileSync, spawn } from "node:child_process";
import fs from "node:fs";
import path from "node:path";
import { _android } from "playwright-core";
import { App, MANGADL_ROOT } from "./app.mjs";

export const PKG = "dev.mangadl.app";
/** dataDir приложения (= cwd run-as = Tauri app_data_dir). */
const DATA_DIR = `/data/user/0/${PKG}`;
const SEED_HOME = "e2e-home";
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
 * Устройство Playwright + страница WebView процесса `pid`. page() на раннем
 * старте иногда не отвечает, а AndroidWebView кэширует зависший промис —
 * поэтому повтор идёт с НОВЫМ подключением к устройству.
 * omitDriverInstall: иначе Playwright ставит свой драйвер-APK на КАЖДОЕ
 * подключённое устройство, включая настоящие телефоны. Нам нужен только WebView.
 */
async function attachWebView(serial, pid, attempts = 3) {
  const socketName = `webview_devtools_remote_${pid}`;
  for (let i = 1; ; i++) {
    const device = (await _android.devices({ omitDriverInstall: true })).find((d) => d.serial() === serial);
    if (!device) throw new Error(`Playwright не видит ${serial} через adb`);
    try {
      const webview = await device.webView({ pkg: PKG, socketName }, { timeout: 30_000 });
      const page = await Promise.race([
        webview.page(),
        new Promise((_, fail) => setTimeout(() => fail(new Error("WebView не отдал страницу за 20 с")), 20_000)),
      ]);
      return { device, page };
    } catch (e) {
      await device.close().catch(() => {});
      if (i >= attempts) throw e;
      await sleep(2000);
    }
  }
}

/**
 * @param {object} o
 * @param {number} o.cdpPort  номер «устройства» в отчёте (S5: 9325); forward делает Playwright
 * @param {string} [o.apk]    APK для установки; null — не ставить (уже стоит)
 * @param {string} [o.mockUrl] mock-сайт на ПК (http://127.0.0.1:PORT) → adb reverse
 * @param {object} [o.env]    доп. переменные в e2e.env
 * @param {string} [o.avd]    имя AVD (mangadl)
 * @param {string} [o.serial] конкретный эмулятор (emulator-5554)
 * @param {object} [o.seed]   файлы дома экземпляра { "app-data/accounts/…": содержимое }:
 *                            кладутся в песочницу, в e2e.env — MANGADL_HOME на этот дом
 *                            (вход без Google, как seedHome на ПК)
 */
export async function launchAndroidApp({ cdpPort, apk = DEFAULT_APK, mockUrl, env = {}, avd, serial, seed }) {
  const emu = await ensureEmulator({ avd, serial });
  const s = emu.serial;
  if (apk) {
    if (!fs.existsSync(apk)) throw new Error(`нет APK ${apk}\nсобери: node tools/e2e/build-android.mjs`);
    adb(s, "install", "-r", apk);
  }
  adb(s, "shell", "am", "force-stop", PKG);
  adb(s, "shell", "pm", "clear", PKG); // чистые данные приложения на каждый прогон
  // Разрешение на уведомления выдаём заранее: на первой скачке приложение
  // спрашивает его (S5 § 7), и системный диалог перекрыл бы клики сценария.
  // Сценарий, проверяющий сам диалог, делает `pm revoke`.
  adb(s, "shell", "pm", "grant", PKG, "android.permission.POST_NOTIFICATIONS");

  const vars = { ...env };
  if (mockUrl) {
    // adb reverse: 127.0.0.1:port в эмуляторе = mock на ПК. Не 10.0.2.2: эмулятор,
    // запущенный при HTTP_PROXY (VPN-прокси этого ПК), гонит TCP гостя через прокси,
    // и 10.0.2.2 до ПК не доходит (проверено: без прокси работает, с ним — нет).
    const port = new URL(mockUrl).port;
    adb(s, "reverse", `tcp:${port}`, `tcp:${port}`);
    vars.MANGADL_E2E_MOCK = mockUrl;
  }
  // Локальный сервер стенда на ПК (MANGADL_SERVER=http://127.0.0.1:PORT) — тоже adb reverse.
  const srv = vars.MANGADL_SERVER && new URL(vars.MANGADL_SERVER);
  if (srv && ["127.0.0.1", "localhost"].includes(srv.hostname)) {
    adb(s, "reverse", `tcp:${srv.port}`, `tcp:${srv.port}`);
  }
  if (seed) {
    vars.MANGADL_HOME = `${DATA_DIR}/${SEED_HOME}`;
    for (const [rel, content] of Object.entries(seed)) {
      const dir = path.posix.dirname(`${SEED_HOME}/${rel}`);
      execFileSync(ADB, ["-s", s, "shell", `run-as ${PKG} sh -c 'mkdir -p ${dir} && cat > ${SEED_HOME}/${rel}'`], {
        input: content,
      });
    }
  }
  const text = Object.entries(vars)
    .map(([k, v]) => `${k}=${v}`)
    .join("\n");
  // run-as работает в debug-APK; cwd = dataDir приложения = Tauri app_data_dir.
  // adb склеивает аргументы в строку для sh устройства: без кавычек `>` уходит
  // во внешнюю оболочку (cwd /, read-only), а не внутрь run-as.
  execFileSync(ADB, ["-s", s, "shell", `run-as ${PKG} sh -c 'cat > e2e.env'`], { input: text + "\n" });

  adb(s, "shell", "monkey", "-p", PKG, "-c", "android.intent.category.LAUNCHER", "1");
  // pid НОВОГО процесса: после pm clear Playwright ещё видит WebView убитого,
  // и webView({pkg}) мог вернуть его — page() тогда висел на мёртвом сокете.
  const pid = await until("процесс приложения", async () => adb(s, "shell", "pidof", PKG) || null, 30_000, 300);
  // Подключаться только после появления сокета devtools: webView() до него
  // успевал «найти» WebView, а page() потом висел (замер: сокет ~2 с от старта).
  const socket = `webview_devtools_remote_${pid}`;
  await until("сокет WebView devtools", async () => adb(s, "shell", "cat", "/proc/net/unix").includes(socket), 30_000, 300);
  // connectOverCDP с Android WebView не работает («Browser context management
  // is not supported») — берём родной _android Playwright: он сам находит
  // webview_devtools_remote_<pid> и делает adb forward.
  let device = null;
  const shutdown = async () => {
    await device?.close().catch(() => {});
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
    const attached = await attachWebView(s, pid);
    device = attached.device;
    const page = attached.page;
    const app = new App({ browser: null, page, home: null, cdpPort, platform: "android", shutdown });
    app.serial = s;
    // Процесс перезапустился сам (нажатие на уведомление после убийства) —
    // подключиться к WebView нового процесса; page() прежнего мёртв.
    app.reattach = async () => {
      await device?.close().catch(() => {});
      const pid2 = await until("новый процесс", async () => adb(s, "shell", "pidof", PKG) || null, 30_000, 300);
      const sock = `webview_devtools_remote_${pid2}`;
      await until("сокет WebView devtools", async () => adb(s, "shell", "cat", "/proc/net/unix").includes(sock), 30_000, 300);
      const again = await attachWebView(s, pid2);
      device = again.device;
      app.page = again.page;
      app.page.on("pageerror", (e) => app.errors.push({ text: String(e), stack: e.stack, url: app.page.url(), t: Date.now() }));
      return app;
    };
    // Снимок экрана — adb screencap: page.screenshot() на Android WebView
    // размножает кадр плиткой (неверный DPR), а screencap — честный экран.
    app.screenshot = async (file) => {
      fs.writeFileSync(file, execFileSync(ADB, ["-s", s, "exec-out", "screencap", "-p"], { maxBuffer: 64 << 20 }));
      return file;
    };
    return app;
  } catch (e) {
    await shutdown();
    throw e;
  }
}
