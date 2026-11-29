// Тихая установка E2E-сборки (identifier dev.mangadl.app.e2e) → запуск
// установленного exe под стендом → удаление (S4 § 11.4). Перед прогоном:
// node tools/e2e/build.mjs --installer   (или env MANGADL_E2E_SETUP=<setup.exe>)
import fs from "node:fs";
import path from "node:path";
import { MANGADL_ROOT } from "../lib/app.mjs";
import { waitReady } from "../lib/flows.mjs";
import { isRegistered, uninstallApp, E2E_PRODUCT } from "../lib/installer.mjs";

function latestSetup() {
  if (process.env.MANGADL_E2E_SETUP) return process.env.MANGADL_E2E_SETUP;
  const dir = path.join(MANGADL_ROOT, "target/e2e");
  const all = fs.existsSync(dir) ? fs.readdirSync(dir).filter((f) => /^MangaDL-E2E-.*-setup\.exe$/.test(f)) : [];
  if (!all.length) throw new Error("нет установщика: node tools/e2e/build.mjs --installer");
  return path.join(dir, all.map((f) => [f, fs.statSync(path.join(dir, f)).mtimeMs]).sort((a, b) => b[1] - a[1])[0][0]);
}

export default async function install({ launch, install, journal }) {
  const inst = await journal.step("Тихая установка в tmp", async () => {
    const i = install(latestSetup());
    if (!isRegistered()) throw new Error(`нет записи «${E2E_PRODUCT}» в HKCU\\…\\Uninstall`);
    return { dir: i.dir, exe: path.basename(i.exe) };
  });

  const { exe } = inst;
  const app = await launch({ bin: path.join(inst.dir, exe) });
  await journal.step("Установленный exe стартует под стендом", async () => {
    await waitReady(app);
    const boot = await app.invoke("app_bootstrap");
    if (!boot.devtools) throw new Error("E2E-сборка без devtools: CDP-хуки S4 не будут доступны");
    return { sources: boot.sources.map((s) => s.id) };
  });
  await app.close();

  await journal.step(
    "Удаление: папка и запись в реестре исчезли",
    async () => {
      await uninstallApp(inst.dir);
      if (fs.existsSync(inst.dir)) throw new Error(`папка осталась: ${inst.dir}`);
      if (isRegistered()) throw new Error("запись в реестре осталась");
    },
    { shot: false },
  );
}
