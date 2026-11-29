// S4: трей, закрытие в трей, автозапуск, один экземпляр (спека §8, §11.4).
import { spawn, execFileSync } from "node:child_process";
import fs from "node:fs";
import os from "node:os";
import path from "node:path";
import { DEFAULT_BIN } from "../../e2e/lib/app.mjs";
import { alive, waitExit } from "../lib/proc.mjs";

const sleep = (ms) => new Promise((r) => setTimeout(r, ms));
const RUN_KEY = "HKCU\\Software\\Microsoft\\Windows\\CurrentVersion\\Run";
const runValue = (name) => {
  try {
    return execFileSync("reg", ["query", RUN_KEY, "/v", name], { encoding: "utf8", stdio: ["ignore", "pipe", "ignore"] });
  } catch {
    return null; // значения нет
  }
};
const until = async (fn, what, ms = 10_000) => {
  for (const end = Date.now() + ms; Date.now() < end; await sleep(250)) if (await fn()) return;
  throw new Error(`не дождались: ${what}`);
};

export default async function tray({ launch, journal }) {
  const app = await launch({ env: { MANGADL_SINGLE_INSTANCE: "1" } });
  const state = () => app.invoke("tray_debug_state");

  await journal.step("Трей есть, окно видно", async () => {
    const s = await state();
    if (!s.tray_visible || !s.window_visible) throw new Error(JSON.stringify(s));
    return s;
  });

  await journal.step("Подсказка значка", async () => {
    await app.invoke("tray_status", { text: "качается: Тест 1/3" });
    const s = await state();
    if (s.tooltip !== "MangaDL · качается: Тест 1/3") throw new Error(s.tooltip);
  });

  await journal.step("Крестик прячет окно, процесс жив", async () => {
    await app.invoke("tray_debug_close");
    await until(async () => !(await state()).window_visible, "окно скрыто");
    if (!(await alive(app))) throw new Error("процесс не отвечает");
  });

  await journal.step("«Открыть» из меню возвращает окно", async () => {
    await app.invoke("tray_debug_click", { id: "open" });
    await until(async () => (await state()).window_visible, "окно видно");
  });

  await journal.step("Второй запуск не плодит процесс и показывает окно", async () => {
    await app.invoke("tray_debug_close");
    await until(async () => !(await state()).window_visible, "окно скрыто");
    const home = fs.mkdtempSync(path.join(os.tmpdir(), "mangadl-s4-second-"));
    const second = spawn(process.env.MANGADL_E2E_BIN ?? DEFAULT_BIN, [], {
      // Свой профиль WebView2: если плагин не сработает, второй экземпляр
      // всё равно не тронет профиль пользователя.
      env: {
        ...process.env,
        MANGADL_HOME: home,
        WEBVIEW2_USER_DATA_FOLDER: path.join(home, "webview2"),
        MANGADL_SINGLE_INSTANCE: "1",
      },
      stdio: "ignore",
    });
    const code = await Promise.race([
      new Promise((r) => second.once("exit", r)),
      sleep(15_000).then(() => "timeout"),
    ]);
    if (code === "timeout") {
      second.kill();
      throw new Error("второй экземпляр не завершился");
    }
    await until(async () => (await state()).window_visible, "окно первого показано");
    fs.rmSync(home, { recursive: true, force: true });
  });

  await journal.step("Автозапуск: своё значение в реестре и снятие", async () => {
    await app.invoke("autostart_set", { enabled: true });
    const v = runValue("MangaDL E2E");
    if (!v || !v.includes("--autostart")) throw new Error(`Run: ${v}`);
    if (!(await app.invoke("autostart_get"))) throw new Error("autostart_get = false");
    await app.invoke("autostart_set", { enabled: false });
    if (runValue("MangaDL E2E")) throw new Error("значение не удалено");
  });

  await journal.step("Трей выключен → крестик = выход", async () => {
    await app.invoke("tray_set", { enabled: false });
    if ((await state()).tray_visible) throw new Error("значок не скрыт");
    await app.invoke("tray_debug_close").catch(() => {});
    await waitExit(app, 15_000);
  });
}
