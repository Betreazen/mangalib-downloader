// Мобильный плагин tauri-plugin-mangadl-mobile (спека S5 § 3, спайк S5-04):
// команды доходят до Kotlin на Android и отвечают заглушками на ПК.
import { execFileSync } from "node:child_process";
import path from "node:path";
import { waitReady } from "../lib/flows.mjs";

const ADB = path.join(process.env.ANDROID_HOME ?? path.join(process.env.LOCALAPPDATA ?? "", "Android/Sdk"), "platform-tools/adb.exe");
const adb = (serial, ...a) => execFileSync(ADB, ["-s", serial, ...a], { encoding: "utf8" });

export default async function plugin({ launch, journal, android }) {
  const app = await launch();
  await journal.step("Приложение готово", () => waitReady(app));

  await journal.step("insets: системные отступы", async () => {
    const ins = await app.invoke("plugin:mangadl-mobile|insets");
    for (const k of ["top", "bottom", "left", "right"]) {
      if (typeof ins[k] !== "number") throw new Error(`нет числа ${k}: ${JSON.stringify(ins)}`);
    }
    // Телефон: статус-бар сверху есть всегда. ПК: отступов нет.
    if (android ? !(ins.top > 0) : ins.top !== 0) throw new Error(`insets ${JSON.stringify(ins)}`);
    return ins;
  });

  await journal.step("open_url отклоняет не-http ссылки", async () => {
    const err = await app.invoke("plugin:mangadl-mobile|open_url", { url: "file:///etc/hosts" }).then(
      () => null,
      (e) => String(e),
    );
    if (!err?.includes("http")) throw new Error(`ждали отказ, получили ${err}`);
    return { err };
  });

  if (android) {
    await journal.step("open_url открывает браузер, приложение живо", async () => {
      await app.invoke("plugin:mangadl-mobile|open_url", { url: "https://example.com" });
      let top = "";
      for (let i = 0; i < 20 && !/chrome|browser/i.test(top); i++) {
        await new Promise((r) => setTimeout(r, 500));
        top = adb(app.serial, "shell", "dumpsys", "activity", "activities").split("\n").find((l) => /topResumedActivity/.test(l)) ?? "";
      }
      if (!/chrome|browser/i.test(top)) throw new Error(`браузер не открылся: ${top.trim()}`);
      adb(app.serial, "shell", "input", "keyevent", "KEYCODE_BACK"); // назад в приложение
      await new Promise((r) => setTimeout(r, 1500));
      const boot = await app.invoke("app_bootstrap");
      return { browser: top.trim(), desktop: boot.desktop };
    }, { shot: false });
  }
}
