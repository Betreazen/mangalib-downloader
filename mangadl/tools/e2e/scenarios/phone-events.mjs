// События телефона (спека S5 § 7, § 9): уведомление через мобильный плагин
// видно в шторке; подсказка трекера → автоскачка/уведомление «Новые главы»
// (серверный путь подсказок от платформы не зависит — сценарии S3 на ПК);
// проверка latest.json находит запись android-<arch>, приходит уведомление,
// «Обновить до X» открывает ссылку на APK в браузере; нажатие на уведомление
// в шторке открывает его экран (notify://open, как на ПК) — и у свёрнутого
// приложения, и после убийства процесса. Только эмулятор.
import { execFileSync } from "node:child_process";
import path from "node:path";
import { launchSignedIn, MOCK_TITLE } from "../lib/flows.mjs";

const ADB = path.join(process.env.ANDROID_HOME ?? path.join(process.env.LOCALAPPDATA ?? "", "Android/Sdk"), "platform-tools/adb.exe");

export default async function phoneEvents({ launch, server, journal, mock, android }) {
  if (!android || !mock) throw new Error("phone-events — сценарий для --android с mock-сайтом");
  const env = { MANGADL_UPDATE_ENDPOINT: `${mock.url}/update/latest.json` };
  const { app } = await launchSignedIn({ launch, server, android }, { port: 8790, name: "e2e-phone", env });
  const adb = (...a) => execFileSync(ADB, ["-s", app.serial, "shell", ...a], { encoding: "utf8" });
  const notes = () => adb("dumpsys", "notification", "--noredact");
  const until = async (fn, ms, what) => {
    for (const end = Date.now() + ms; Date.now() < end; await new Promise((r) => setTimeout(r, 500))) if (await fn()) return;
    throw new Error(`не дождались: ${what}`);
  };
  // Настоящее нажатие: шторка → узел с текстом (uiautomator) → tap в центр.
  const tapNotification = async (text) => {
    adb("cmd", "statusbar", "expand-notifications");
    let xy = null;
    await until(() => {
      adb("uiautomator", "dump", "/sdcard/e2e-ui.xml");
      const m = adb("cat", "/sdcard/e2e-ui.xml").match(new RegExp(`text="${text}"[^>]*bounds="\\[(\\d+),(\\d+)\\]\\[(\\d+),(\\d+)\\]"`));
      if (m) xy = [(+m[1] + +m[3]) >> 1, (+m[2] + +m[4]) >> 1];
      return xy;
    }, 15_000, `уведомление «${text}» в шторке`);
    adb("input", "tap", String(xy[0]), String(xy[1]));
  };
  // pidof без процесса выходит с кодом 1.
  const pidOf = () => {
    try {
      return adb("pidof", "dev.mangadl.app").trim();
    } catch {
      return "";
    }
  };
  const hashIs = (h) => app.page.evaluate(() => location.hash).then((x) => x.startsWith(h), () => false);
  const send = (title, route) => app.invoke("notify_show", { note: { title, body: "нажми меня", route } });

  // Нажатия — первыми: от 4 уведомлений Android сворачивает их в группу, и
  // tap по тексту попадает в заголовок группы (без маршрута), а не в само уведомление.
  await journal.step("Нажатие на уведомление у свёрнутого приложения → его экран", async () => {
    await app.page.evaluate(() => (location.hash = "#/"));
    const title = `E2E тёплое ${Date.now()}`;
    await send(title, "about");
    adb("input", "keyevent", "KEYCODE_HOME");
    await tapNotification(title);
    await until(() => hashIs("#/settings/about"), 15_000, "переход на «О программе»");
    return { hash: await app.page.evaluate(() => location.hash) };
  });

  await journal.step("Нажатие после убийства процесса → холодный старт на экране уведомления", async () => {
    await app.page.evaluate(() => (location.hash = "#/"));
    const title = `E2E холодное ${Date.now()}`;
    await send(title, "/mine");
    adb("input", "keyevent", "KEYCODE_HOME");
    const pid = pidOf();
    // Как убийство системой в фоне: уведомления остаются (force-stop их бы снял).
    adb("run-as", "dev.mangadl.app", "kill", "-9", pid);
    await until(() => !pidOf(), 10_000, "процесс убит");
    await tapNotification(title);
    await app.reattach();
    await until(() => hashIs("#/mine"), 30_000, "переход на «Моё»");
    return { hash: await app.page.evaluate(() => location.hash) };
  });

  await journal.step(
    "Уведомление-событие через плагин видно в шторке",
    async () => {
      const text = `E2E событие ${Date.now()}`;
      await app.invoke("notify_show", { note: { title: "MangaDL E2E", body: text } });
      await until(() => notes().includes(text), 10_000, text);
      return { text };
    },
    { shot: false },
  );

  await journal.step(
    "Подсказка трекера → уведомление «Новые главы»",
    async () => {
      // Тайтл с uid в библиотеке: одна глава с mock-сайта.
      const outputRoot = await app.invoke("default_output_dir");
      const chapters = await app.invoke("get_chapters", { sourceId: "mock", mangaId: "e2e-1" });
      await app.invoke("download_chapters", {
        sourceId: "mock",
        mangaId: "e2e-1",
        mangaTitle: MOCK_TITLE,
        cover: null,
        chapters: chapters.slice(0, 1),
        outputRoot,
        opts: { make_cbz_files: false, skip_existing: true },
      });
      const t = (await app.invoke("library_list", { outputRoot })).find((x) => x.title === MOCK_TITLE);
      const uid = (await app.invoke("library_title", { outputRoot, dir: t.dir })).meta?.uid;
      if (!uid) throw new Error(`нет uid у тайтла: ${JSON.stringify(t)}`);
      // Подсказка, как её шлёт AccountHub после SSE трекера (S3 §6.2): глава 9 — новая.
      await app.page.evaluate(
        (payload) => window.__TAURI_INTERNALS__.invoke("plugin:event|emit", { event: "tracker://hints", payload }),
        [{ uid, source_id: "mock", new: ["1-9"] }],
      );
      await until(() => notes().includes(`Новые главы: ${MOCK_TITLE}`), 15_000, "«Новые главы»");
      return { uid };
    },
    { shot: false },
  );

  await journal.step("Проверка находит APK 99.0.0 и уведомляет", async () => {
    const s = await app.invoke("update_check");
    if (!s.configured || s.available !== "99.0.0" || s.error) throw new Error(JSON.stringify(s));
    await until(() => notes().includes("Доступна версия 99.0.0"), 10_000, "«Доступна версия 99.0.0»");
    return s;
  }, { shot: false });

  await journal.step("«О программе»: кнопка «Обновить до 99.0.0»", async () => {
    await app.page.evaluate(() => (location.hash = "#/settings/about"));
    await app.page.getByRole("button", { name: "Обновить до 99.0.0" }).waitFor({ timeout: 15_000 });
  });

  await journal.step(
    "«Обновить» открывает ссылку на APK в браузере",
    async () => {
      await app.page.getByRole("button", { name: "Обновить до 99.0.0" }).click();
      let top = "";
      for (let i = 0; i < 20 && !/chrome|browser/i.test(top); i++) {
        await new Promise((r) => setTimeout(r, 500));
        top = adb("dumpsys", "activity", "activities").split("\n").find((l) => /topResumedActivity/.test(l)) ?? "";
      }
      if (!/chrome|browser/i.test(top)) throw new Error(`браузер не открылся: ${top.trim()}`);
      adb("input", "keyevent", "KEYCODE_BACK"); // назад в приложение
      return { browser: top.trim() };
    },
    { shot: false },
  );
}
