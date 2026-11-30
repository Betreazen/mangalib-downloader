// Аудит React-UI на узком экране телефона (S5, Q-S5-7: мобильная вёрстка —
// за S5). Обход всех экранов со снимками (adb screencap); ошибка навигации не
// валит обход — пишется в журнал. Не проверка, а материал для мобильной вёрстки.
//   node tools/e2e/run.mjs mobile-audit --android
import { go, LIBRARY, launchSignedIn, MOCK_TITLE, waitShell } from "../lib/flows.mjs";

export default async function mobileAudit({ launch, server, journal, android }) {
  if (!android) throw new Error("mobile-audit — сценарий для --android");
  const { app } = await launchSignedIn({ launch, server, android }, { port: 8790, name: "e2e-phone" });
  const page = app.page;
  const pause = (ms = 1200) => new Promise((r) => setTimeout(r, ms));
  // Шаг-снимок: ошибка не останавливает обход.
  const screen = (title, fn) =>
    journal.step(title, async () => {
      try {
        await fn();
        await pause();
        return { ok: true, width: await page.evaluate(() => innerWidth), scrollW: await page.evaluate(() => document.documentElement.scrollWidth) };
      } catch (e) {
        await pause(300);
        return { navigationError: String(e.message ?? e).split("\n")[0] };
      }
    });

  await screen("Главная", () => waitShell(app));

  // Контент для «Моё» и читалки — скачка через IPC (экран тут не важен).
  await journal.step(
    "Подготовка: скачать тайтл через IPC",
    async () => {
      const outputRoot = await app.invoke("default_output_dir");
      const chapters = await app.invoke("get_chapters", { sourceId: "mock", mangaId: "e2e-1" });
      const r = await app.invoke("download_chapters", {
        sourceId: "mock",
        mangaId: "e2e-1",
        mangaTitle: MOCK_TITLE,
        cover: null,
        chapters,
        outputRoot,
        opts: { make_cbz_files: false, skip_existing: true },
      });
      return { done: r.chapters_done };
    },
    { shot: false },
  );

  await screen("Поиск: результаты", async () => {
    await go(app, /Поиск/);
    const field = page.getByLabel("Найти мангу");
    await field.fill("e2e");
    await field.press("Enter");
    await page.getByRole("link", { name: new RegExp(MOCK_TITLE) }).first().waitFor({ timeout: 15_000 });
  });

  await screen("Тайтл", async () => {
    await page.getByRole("link", { name: new RegExp(MOCK_TITLE) }).first().click();
  });

  await screen("Тайтл: «Точнее» раскрыто", async () => {
    await page.getByRole("button", { name: /Точнее/ }).first().click();
  });

  await screen("Моё", () => go(app, LIBRARY));

  await screen("Читалка", async () => {
    await page.getByRole("link", { name: new RegExp(MOCK_TITLE) }).first().click();
    await page.getByRole("link", { name: /▶ (Читать с начала|Продолжить)/ }).click();
    await page.getByRole("img", { name: /^стр\. \d+$/ }).first().waitFor({ timeout: 15_000 });
  });

  await screen("Топ-100", async () => {
    await page.keyboard.press("Escape"); // выйти из читалки
    await pause(500);
    await go(app, /Топ-100/);
  });

  await screen("Загрузки (панель)", async () => {
    await page.getByRole("button", { name: /Загрузки/ }).first().click();
  });

  await screen("Настройки", async () => {
    await page.keyboard.press("Escape");
    await go(app, /Настройки/);
  });
}
