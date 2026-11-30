// Общая папка на телефоне (спека S5 § 8): без «Доступа ко всем файлам» вывод —
// внутри приложения; с ним pick_output_dir отдаёт /storage/emulated/0/MangaDL,
// скачка ложится туда и видна снаружи приложения. Только эмулятор.
import { execFileSync } from "node:child_process";
import path from "node:path";
import { waitReady } from "../lib/flows.mjs";

const ADB = path.join(process.env.ANDROID_HOME ?? path.join(process.env.LOCALAPPDATA ?? "", "Android/Sdk"), "platform-tools/adb.exe");
const PKG = "dev.mangadl.app";
const SHARED = "/storage/emulated/0/MangaDL";

export default async function storage({ launch, journal, mock, android }) {
  if (!android) throw new Error("storage — сценарий для --android");
  const app = await launch();
  const adb = (...a) => execFileSync(ADB, ["-s", app.serial, "shell", ...a], { encoding: "utf8" }).trim();
  // Не трогаем appop до шагов: отзыв доступа к хранилищу Android делает,
  // убивая процесс приложения. После pm clear он и так «default».
  adb("rm", "-rf", SHARED); // только тестовая папка эмулятора

  await journal.step("Без разрешения: папка внутри приложения", async () => {
    await waitReady(app);
    const st = await app.invoke("plugin:mangadl-mobile|storage_status");
    if (st.allFiles) throw new Error(`разрешение уже есть: ${JSON.stringify(st)}`);
    const dir = await app.invoke("default_output_dir");
    if (dir.startsWith(SHARED)) throw new Error(`без разрешения вывод в общей папке: ${dir}`);
    return { status: st, dir };
  });

  await journal.step("С разрешением: выбор папки = общая MangaDL", async () => {
    adb("appops", "set", PKG, "MANAGE_EXTERNAL_STORAGE", "allow");
    const st = await app.invoke("plugin:mangadl-mobile|storage_status");
    if (!st.allFiles || st.sharedDir !== SHARED) throw new Error(JSON.stringify(st));
    const dir = await app.invoke("pick_output_dir");
    if (dir !== SHARED) throw new Error(`pick_output_dir = ${dir}`);
    return { dir };
  });

  await journal.step("Скачка в общую папку видна снаружи приложения", async () => {
    // Скачка напрямую через IPC — экран тут не важен, важно, куда легли файлы.
    const chapters = await app.invoke("get_chapters", { sourceId: "mock", mangaId: "e2e-1" });
    const report = await app.invoke("download_chapters", {
      sourceId: "mock",
      mangaId: "e2e-1",
      mangaTitle: "Тестовая манга E2E",
      cover: null,
      chapters: chapters.slice(0, 1),
      outputRoot: SHARED,
      opts: { make_cbz_files: false, skip_existing: true },
    });
    if (report.chapters_done !== 1) throw new Error(JSON.stringify(report));
    const files = adb("ls", "-R", `${SHARED}/Library`);
    if (!/001\.jpg|\.png|\.webp/.test(files)) throw new Error(`на диске:\n${files}`);
    return { done: report.chapters_done, files: files.split("\n").filter((l) => l.trim()).slice(0, 6) };
  });

  // Уборка в конце (убьёт процесс — шаги уже прошли).
  adb("appops", "set", PKG, "MANAGE_EXTERNAL_STORAGE", "default");
  adb("rm", "-rf", SHARED);
  void mock;
}
