// Скачка в свёрнутом приложении (спека S5 § 10.3 п. 3, § 7): 40 глав, сразу
// HOME — foreground-service держит процесс, по окончании итоговое уведомление,
// главы на диске. Только эмулятор. React-UI (S2): роли и подписи.
import { execFileSync } from "node:child_process";
import path from "node:path";
import { go, launchSignedIn, waitShell } from "../lib/flows.mjs";

const ADB = path.join(process.env.ANDROID_HOME ?? path.join(process.env.LOCALAPPDATA ?? "", "Android/Sdk"), "platform-tools/adb.exe");
const TITLE = "Длинный тайтл E2E";

export default async function downloadBg({ launch, server, journal, android }) {
  if (!android) throw new Error("download-bg — сценарий для --android");
  const { app } = await launchSignedIn({ launch, server, android }, { port: 8790, name: "e2e-phone" });
  const adb = (...a) => execFileSync(ADB, ["-s", app.serial, "shell", ...a], { encoding: "utf8" });
  const until = async (fn, ms, what) => {
    for (const end = Date.now() + ms; Date.now() < end; await new Promise((r) => setTimeout(r, 1000))) if (fn()) return;
    throw new Error(`не дождались: ${what}`);
  };

  await journal.step("Вход, каркас на экране", () => waitShell(app));

  await journal.step("Поставить в скачку 40 глав", async () => {
    await go(app, /Поиск/);
    const field = app.page.getByLabel("Найти мангу");
    await field.fill("длинный");
    await field.press("Enter");
    await app.page.getByRole("link", { name: new RegExp(TITLE) }).first().click();
    await app.page.getByRole("heading", { level: 1, name: TITLE }).waitFor();
    const all = app.page.getByRole("button", { name: /Скачать всё · 40 гл\./ });
    await all.waitFor({ timeout: 30_000 });
    await all.click();
  });

  await journal.step(
    "Свернуть: сервис на переднем плане",
    async () => {
      adb("input", "keyevent", "KEYCODE_HOME");
      const svc = () => adb("dumpsys", "activity", "services", "dev.mangadl.app");
      await until(() => /DownloadService[\s\S]*isForeground=true/.test(svc()), 15_000, "сервис скачки");
    },
    { shot: false },
  );

  await journal.step(
    "В фоне скачка дошла до конца: итоговое уведомление",
    async () => {
      const notes = () => adb("dumpsys", "notification", "--noredact");
      await until(() => notes().includes("Скачано глав: 40"), 240_000, "«Скачано глав: 40»");
      if (/DownloadService/.test(adb("dumpsys", "activity", "services", "dev.mangadl.app"))) {
        throw new Error("сервис не остановился");
      }
    },
    { shot: false },
  );

  await journal.step("Вернуться: все 40 глав в библиотеке", async () => {
    adb("monkey", "-p", "dev.mangadl.app", "-c", "android.intent.category.LAUNCHER", "1");
    const outputRoot = await app.invoke("default_output_dir");
    const t = (await app.invoke("library_list", { outputRoot })).find((x) => x.title === TITLE);
    if (t?.chapters !== 40) throw new Error(`в библиотеке: ${JSON.stringify(t)}`);
    return { chapters: t.chapters };
  });
}
