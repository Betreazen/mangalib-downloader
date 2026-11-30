// Мобильный плагин tauri-plugin-mangadl-mobile (спека S5 § 3, спайк S5-04):
// команды доходят до Kotlin на Android и отвечают заглушками на ПК.
import { execFileSync } from "node:child_process";
import path from "node:path";
import { waitReady } from "../lib/flows.mjs";

const ADB = path.join(process.env.ANDROID_HOME ?? path.join(process.env.LOCALAPPDATA ?? "", "Android/Sdk"), "platform-tools/adb.exe");
const adb = (serial, ...a) => execFileSync(ADB, ["-s", serial, ...a], { encoding: "utf8" });
const topActivity = (serial) =>
  adb(serial, "shell", "dumpsys", "activity", "activities")
    .split("\n")
    .find((l) => /topResumedActivity/.test(l)) ?? "";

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
    await journal.step("Сессия в Keystore: записать → прочитать → удалить", async () => {
      const ok = await app.invoke("plugin:mangadl-mobile|session_selftest");
      if (ok !== true) throw new Error(`самотест Keystore: ${ok}`);
      return { ok };
    });

    await journal.step("Вход Google доходит до Credential Manager (фиктивный client ID)", async () => {
      // Настоящего Web client ID у стенда нет: ждём внятный отказ Credential
      // Manager (нет аккаунта / конфигурация), а не падение приложения.
      const res = await app.invoke("plugin:mangadl-mobile|google_sign_in_probe", {
        serverClientId: "000000000000-e2e.apps.googleusercontent.com",
      });
      if (res === "ok") throw new Error("фиктивный client ID не должен давать токен");
      await app.invoke("app_bootstrap"); // приложение живо
      // Шторку Google (если всплыла) закрываем; «Назад» на нашем экране закрыл бы само приложение.
      if (!topActivity(app.serial).includes("dev.mangadl.app/")) adb(app.serial, "shell", "input", "keyevent", "KEYCODE_BACK");
      return { credentialManager: res };
    });

    await journal.step("Foreground-service скачки: старт → уведомление → стоп", async () => {
      const svc = () => adb(app.serial, "shell", "dumpsys", "activity", "services", "dev.mangadl.app");
      const notes = () => adb(app.serial, "shell", "dumpsys", "notification", "--noredact");
      const text = `E2E ${Date.now()}`;
      // Android 13+: без разрешения уведомление скрыто (сервис всё равно работает).
      // Пользователя спросит приложение; стенд выдаёт разрешение сам.
      adb(app.serial, "shell", "pm", "grant", "dev.mangadl.app", "android.permission.POST_NOTIFICATIONS");
      await app.invoke("plugin:mangadl-mobile|download_service_probe", { action: "start", text });
      await new Promise((r) => setTimeout(r, 1500));
      const running = svc();
      if (!/DownloadService/.test(running) || !/isForeground=true/.test(running)) {
        throw new Error(`сервис не на переднем плане:\n${running.slice(0, 400)}`);
      }
      const until = async (fn, ms = 5000) => {
        for (const end = Date.now() + ms; Date.now() < end; await new Promise((r) => setTimeout(r, 300))) if (fn()) return true;
        return false;
      };
      if (!(await until(() => notes().includes(text)))) throw new Error("нет постоянного уведомления с прогрессом");
      await app.invoke("plugin:mangadl-mobile|download_service_probe", { action: "stop", text: `Готово ${text}` });
      if (!(await until(() => !/DownloadService/.test(svc())))) throw new Error("сервис не остановился");
      if (!(await until(() => notes().includes(`Готово ${text}`)))) throw new Error("нет итогового уведомления");
      return { foreground: true, ongoing: true, summary: true };
    });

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
