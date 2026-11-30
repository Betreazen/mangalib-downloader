// Смоук на React-UI (S2) против mock-сайта: вход dev-session на локальном
// mangadl-server → реестр из одного mock → поиск → тайтл → скачка → Моё → читалка.
//   cargo build -p mangadl-server && node tools/e2e/build.mjs
// На эмуляторе — тот же вход: засеянный дом в песочнице + adb reverse (S5).
import path from "node:path";
import { downloadAll, openReader, MOCK_TITLE, waitShell, launchSignedIn } from "../lib/flows.mjs";

export default async function smoke({ launch, server, journal, live, android }) {
  if (live) throw new Error("smoke рассчитан на mock-режим (без --live)");
  // S5: на эмуляторе свой порт сервера сессии (8790, ORCHESTRATION.md).
  const app = (await launchSignedIn({ launch, server, android }, android ? { port: 8790, name: "e2e-phone" } : {})).app;
  let outputRoot;

  await journal.step("Запуск: окно и реестр из одного mock", async () => {
    await waitShell(app);
    const boot = await app.invoke("app_bootstrap");
    const ids = boot.sources.map((s) => s.id);
    if (ids.join() !== "mock") throw new Error(`реестр не mock: ${ids}`);
    outputRoot = await app.invoke("default_output_dir");
    // На ПК вывод обязан лежать в изолированной папке; Android и так в песочнице.
    if (app.outputRoot && path.resolve(outputRoot) !== path.resolve(app.outputRoot)) {
      throw new Error(`вывод не изолирован: ${outputRoot}`);
    }
    return { platform: app.platform, sources: ids, outputRoot };
  });

  await journal.step("Поиск → тайтл → скачать все главы", async () => {
    const r = await downloadAll(app);
    if (r.done !== 2 || r.locked !== 1) throw new Error(`отчёт ${JSON.stringify(r)}, ждали 2 скачано и 1 платную`);
    return r;
  });

  await journal.step("Библиотека видит 2 главы на диске", async () => {
    const titles = await app.invoke("library_list", { outputRoot });
    const t = titles.find((x) => x.title === MOCK_TITLE);
    if (t?.chapters !== 2) throw new Error(`в библиотеке: ${JSON.stringify(titles)}`);
    return { dir: t.dir, chapters: t.chapters };
  });

  await journal.step("Библиотека → читалка", () => openReader(app));

  await journal.step("Без ошибок страницы", async () => {
    if (app.errors.length) throw new Error(app.errors.map((e) => e.text).join("\n"));
  });
}
