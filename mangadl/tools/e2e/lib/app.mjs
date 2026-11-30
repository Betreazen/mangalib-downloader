// Запуск MangaDL.exe под управлением стенда: изолированные папки, WebView2 с
// CDP-портом, Playwright connectOverCDP. Один вызов launchApp = один экземпляр
// («устройство»); два вызова с разными портами/папками = два устройства.
import { execFileSync, spawn } from "node:child_process";
import fs from "node:fs";
import os from "node:os";
import path from "node:path";
import { fileURLToPath } from "node:url";
import { chromium } from "playwright-core";

const HERE = path.dirname(fileURLToPath(import.meta.url));
/** Корень `mangadl/` (tools/e2e/lib → ../../..). */
export const MANGADL_ROOT = path.resolve(HERE, "../../..");
/** Копия exe с вшитым фронтом (кладёт build.mjs) — её не перетрёт `cargo test`. */
export const DEFAULT_BIN = path.join(MANGADL_ROOT, "target/e2e/mangadl-tauri.exe");
const BUILD_HINT = "собери: node tools/e2e/build.mjs";

const sleep = (ms) => new Promise((r) => setTimeout(r, ms));

async function waitForCdp(port, proc, timeoutMs) {
  const deadline = Date.now() + timeoutMs;
  while (Date.now() < deadline) {
    if (proc.exitCode !== null) throw new Error(`exe вышел с кодом ${proc.exitCode} до CDP`);
    try {
      const r = await fetch(`http://127.0.0.1:${port}/json/version`);
      if (r.ok) return;
    } catch {
      /* ещё не поднялся */
    }
    await sleep(250);
  }
  throw new Error(`CDP на порту ${port} не поднялся за ${timeoutMs} мс`);
}

/** Главное окно приложения (не окно моста/логина): http://tauri.localhost. */
export async function mainPage(browser, timeoutMs) {
  const deadline = Date.now() + timeoutMs;
  while (Date.now() < deadline) {
    const pages = browser.contexts().flatMap((c) => c.pages());
    const p = pages.find((pg) => /^(https?:\/\/tauri\.localhost|tauri:)/.test(pg.url()));
    if (p) return p;
    if (pages.some((pg) => /localhost:517\d|chrome-error:/.test(pg.url()))) {
      throw new Error(`exe собран без tauri/custom-protocol: грузит vite вместо вшитого фронта\n${BUILD_HINT}`);
    }
    await sleep(200);
  }
  const urls = browser.contexts().flatMap((c) => c.pages().map((p) => p.url()));
  throw new Error(`главное окно не найдено; страницы: ${urls.join(", ") || "нет"}`);
}

/**
 * @param {object} o
 * @param {number} o.cdpPort    порт CDP WebView2 (S1 9221 … S5 9225)
 * @param {string} [o.bin]      путь к exe (по умолчанию target/debug)
 * @param {string} [o.home]     папка данных экземпляра (по умолчанию новая во %TEMP%)
 * @param {string} [o.mockUrl]  URL mock-сервера → реестр = один mock-источник
 * @param {object} [o.env]      доп. env (напр. адрес локального mangadl-server)
 * @param {string[]} [o.args]   аргументы exe (напр. ["--mode","site-test"])
 */
export async function launchApp({ cdpPort, bin = DEFAULT_BIN, home, mockUrl, env = {}, args = [] }) {
  if (!cdpPort) throw new Error("нужен cdpPort");
  if (!fs.existsSync(bin)) {
    throw new Error(`нет бинаря ${bin}\n${BUILD_HINT}`);
  }
  home ??= fs.mkdtempSync(path.join(os.tmpdir(), `mangadl-e2e-${cdpPort}-`));
  fs.mkdirSync(home, { recursive: true });

  const childEnv = {
    ...process.env,
    // Изоляция: всё приложение (tokens, app-data, вывод, лог) — под home…
    MANGADL_HOME: home,
    // …и профиль WebView2 (localStorage настроек, кэш) — тоже.
    WEBVIEW2_USER_DATA_FOLDER: path.join(home, "webview2"),
    WEBVIEW2_ADDITIONAL_BROWSER_ARGUMENTS: `--remote-debugging-port=${cdpPort}`,
    RUST_LOG: process.env.RUST_LOG ?? "warn",
    ...env,
  };
  // Живой режим не должен унаследовать mock из окружения запускающего.
  delete childEnv.MANGADL_E2E_MOCK;
  if (mockUrl) childEnv.MANGADL_E2E_MOCK = mockUrl;

  const stderrLog = fs.createWriteStream(path.join(home, "stderr.log"));
  const proc = spawn(bin, args, { env: childEnv, stdio: ["ignore", "ignore", "pipe"] });
  proc.stderr.pipe(stderrLog);

  let browser;
  try {
    await waitForCdp(cdpPort, proc, 60_000);
    browser = await chromium.connectOverCDP(`http://127.0.0.1:${cdpPort}`);
    const page = await mainPage(browser, 30_000);
    const shutdown = async ({ keepHome }) => {
      if (proc.exitCode === null) {
        // Мягко (WM_CLOSE), как пользователь: при TerminateProcess WebView2 не
        // успевает сбросить localStorage — настройки «не переживали» перезапуск.
        const exited = new Promise((r) => proc.once("exit", r));
        try {
          execFileSync("taskkill", ["/PID", String(proc.pid)], { stdio: "ignore" });
        } catch {
          /* окна нет — добьём ниже */
        }
        if (!(await Promise.race([exited.then(() => true), sleep(5000).then(() => false)]))) {
          proc.kill(); // ponytail: окно ушло в трей (S4) или зависло — тогда жёстко
          await exited;
        }
      }
      if (!keepHome) await rmRetry(home);
    };
    return new App({ browser, page, home, cdpPort, platform: "windows", shutdown, proc });
  } catch (e) {
    proc.kill();
    // Папку не удаляем: в ней stderr.log и mangadl.log для разбора.
    e.message += `\nданные экземпляра (логи; удалить вручную): ${home}`;
    throw e;
  }
}

export class App {
  /** `shutdown({keepHome})` — платформенная часть закрытия (процесс, папки, adb). */
  /** `proc` — процесс exe (только Windows; сценарии S4 смотрят exitCode/spawnfile). */
  constructor({ browser, page, home, cdpPort, platform, shutdown, proc = null }) {
    Object.assign(this, { browser, page, home, cdpPort, platform, shutdown, proc });
    /** Консоль и ошибки страницы: {type, text, t}. */
    this.console = [];
    this.errors = [];
    page.on("console", (m) => this.console.push({ type: m.type(), text: m.text(), t: Date.now() }));
    page.on("pageerror", (e) => this.errors.push({ text: String(e), stack: e.stack, url: page.url(), t: Date.now() }));
  }

  /** Папка вывода по умолчанию на ПК (то, что отдаёт default_output_dir); на Android — null. */
  get outputRoot() {
    return this.home ? path.join(this.home, "MangaDL") : null;
  }

  /** Прямой вызов IPC-команды (как фронт: invoke(cmd, args)). */
  invoke(cmd, args = {}) {
    return this.page.evaluate(([c, a]) => window.__TAURI_INTERNALS__.invoke(c, a), [cmd, args]);
  }

  /** Дождаться текста/селектора на экране. */
  async waitText(text, timeout = 15_000) {
    await this.page.getByText(text, { exact: false }).first().waitFor({ timeout });
  }

  async click(selectorOrText, { timeout = 15_000 } = {}) {
    const loc = selectorOrText.startsWith("css=")
      ? this.page.locator(selectorOrText.slice(4))
      : this.page.getByRole("button", { name: selectorOrText });
    await loc.first().click({ timeout });
  }

  async fill(selector, value) {
    await this.page.locator(selector).first().fill(value);
  }

  async screenshot(file) {
    await this.page.screenshot({ path: file });
    return file;
  }

  /** Закрыть экземпляр; `keepHome` — оставить папку данных для разбора. */
  async close({ keepHome = false } = {}) {
    if (this.closed) return; // сценарий может закрыть сам (напр. перед удалением установки)
    this.closed = true;
    if (this.platform === "windows" && this.proc?.exitCode === null) {
      // Крестик уводит в трей (S4): без трея мягкое закрытие = выход, как у пользователя «Выход».
      await Promise.race([this.invoke("tray_set", { enabled: false }), sleep(3000)]).catch(() => {});
    }
    await this.browser?.close().catch(() => {});
    await this.shutdown({ keepHome });
  }
}

/** Удалить папку с повторами: WebView2 отпускает файлы профиля не сразу. */
export async function rmRetry(dir) {
  for (let i = 0; i < 10; i++) {
    try {
      fs.rmSync(dir, { recursive: true, force: true });
      return;
    } catch {
      await sleep(500);
    }
  }
}
