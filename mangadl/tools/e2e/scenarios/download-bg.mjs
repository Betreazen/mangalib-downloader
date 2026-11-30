// Скачка в свёрнутом приложении (спека S5 § 10.3 п. 3, § 7): 40 глав, сразу
// HOME — foreground-service держит процесс, по окончании итоговое уведомление,
// главы на диске. Только эмулятор.
import { execFileSync } from "node:child_process";
import path from "node:path";
import { go, waitReady } from "../lib/flows.mjs";

const ADB = path.join(process.env.ANDROID_HOME ?? path.join(process.env.LOCALAPPDATA ?? "", "Android/Sdk"), "platform-tools/adb.exe");
const TITLE = "Длинный тайтл E2E";

export default async function downloadBg({ launch, journal, android }) {
  if (!android) throw new Error("download-bg — сценарий для --android");
  const app = await launch();
  const adb = (...a) => execFileSync(ADB, ["-s", app.serial, "shell", ...a], { encoding: "utf8" });
  const until = async (fn, ms, what) => {
    for (const end = Date.now() + ms; Date.now() < end; await new Promise((r) => setTimeout(r, 1000))) if (fn()) return;
    throw new Error(`не дождались: ${what}`);
  };

  await journal.step("Запуск, разрешение на уведомления", async () => {
    await waitReady(app);
    adb("pm", "grant", "dev.mangadl.app", "android.permission.POST_NOTIFICATIONS");
  });

  await journal.step("Поставить в скачку 40 глав", async () => {
    await app.fill("section.search input", "длинный");
    await app.click("Найти");
    await app.waitText(TITLE);
    await app.click("Открыть →");
    await app.waitText("глав 40");
    await app.click("Все");
    await app.page.getByRole("button", { name: /Скачать 40 глав/ }).click();
  });

  await journal.step("Свернуть: сервис на переднем плане", async () => {
    adb("input", "keyevent", "KEYCODE_HOME");
    await until(() => /DownloadService[\s\S]*isForeground=true/.test(adb("dumpsys", "activity", "services", "dev.mangadl.app")), 15_000, "сервис скачки");
  }, { shot: false });

  await journal.step("В фоне скачка дошла до конца: итоговое уведомление", async () => {
    await until(() => adb("dumpsys", "notification", "--noredact").includes("Скачано глав: 40"), 240_000, "«Скачано глав: 40»");
    if (/DownloadService/.test(adb("dumpsys", "activity", "services", "dev.mangadl.app"))) throw new Error("сервис не остановился");
  }, { shot: false });

  await journal.step("Вернуться: все 40 глав в библиотеке", async () => {
    adb("monkey", "-p", "dev.mangadl.app", "-c", "android.intent.category.LAUNCHER", "1");
    const outputRoot = await app.invoke("default_output_dir");
    const t = (await app.invoke("library_list", { outputRoot })).find((x) => x.title === TITLE);
    if (t?.chapters !== 40) throw new Error(`в библиотеке: ${JSON.stringify(t)}`);
    await go(app, /Загрузки/);
    return { chapters: t.chapters };
  });
}
