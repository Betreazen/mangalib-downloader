#!/usr/bin/env node
// Раннер E2E-сценариев: node run.mjs <сценарий> [опции]. Справка — README.md.
import fs from "node:fs";
import path from "node:path";
import { parseArgs } from "node:util";
import { fileURLToPath, pathToFileURL } from "node:url";
import { launchApp, DEFAULT_BIN } from "./lib/app.mjs";
import { launchAndroidApp, DEFAULT_APK } from "./lib/android.mjs";
import { deviceSim } from "./lib/device-sim.mjs";
import { installApp } from "./lib/installer.mjs";
import { Journal } from "./lib/journal.mjs";
import { startMockServer } from "./lib/mock-server.mjs";
import { startServer } from "./lib/server.mjs";

const { values: o, positionals } = parseArgs({
  allowPositionals: true,
  options: {
    port: { type: "string", default: process.env.MANGADL_E2E_CDP_PORT },
    bin: { type: "string", default: process.env.MANGADL_E2E_BIN ?? DEFAULT_BIN },
    android: { type: "boolean", default: false },
    apk: { type: "string", default: DEFAULT_APK },
    "no-install": { type: "boolean", default: false },
    avd: { type: "string", default: "mangadl" },
    serial: { type: "string" },
    live: { type: "boolean", default: false },
    keep: { type: "boolean", default: false },
    out: { type: "string" },
  },
});
const scenario = positionals[0];
if (!scenario) {
  const list = fs.readdirSync(new URL("./scenarios/", import.meta.url)).map((f) => f.replace(/\.mjs$/, ""));
  console.error(
    `использование: node run.mjs <сценарий> [--port 9225] [--bin exe] [--android] [--live] [--keep]\nсценарии: ${list.join(", ")}`,
  );
  process.exit(2);
}
const file = fs.existsSync(scenario)
  ? path.resolve(scenario)
  : fileURLToPath(new URL(`./scenarios/${scenario}.mjs`, import.meta.url));
const { default: run } = await import(pathToFileURL(file).href);

// Телефон — CDP-порт сессии + 100 (S5: 9325), см. спеку S5 § 10.1.
const cdpPort = Number(o.port ?? (o.android ? 9325 : 9225));
const stamp = new Date().toISOString().replace(/[:.]/g, "-").slice(0, 19);
const HERE = path.dirname(fileURLToPath(import.meta.url));
const tag = `${path.basename(scenario, ".mjs")}-${o.android ? "android-" : ""}${cdpPort}-${stamp}`;
const outDir = path.resolve(o.out ?? path.join(HERE, "out", tag));
const journal = new Journal(outDir, scenario);
const mock = o.live ? null : await startMockServer();
const cleanups = []; // установки и device-sim — снимаются в конце в обратном порядке

/**
 * Запуск экземпляра. Первый — порт `--port`; «второе устройство» —
 * launch({ device: 2 }) → порт + 1000 и своя папка данных.
 * С --android — приложение на эмуляторе (порт по умолчанию 9325).
 */
const launch = async ({ device = journal.apps.length + 1, ...rest } = {}) => {
  const port = cdpPort + (device - 1) * 1000;
  const app = o.android
    ? await launchAndroidApp({
        cdpPort: port,
        apk: o["no-install"] || device > 1 ? null : o.apk,
        avd: o.avd,
        serial: o.serial,
        mockUrl: mock?.url,
        ...rest,
      })
    : await launchApp({ cdpPort: port, bin: o.bin, mockUrl: mock?.url, ...rest });
  journal.apps.push(app);
  return app;
};

/** Тихая установка E2E-сборки (S4 § 11.4); удаляется в конце прогона. */
const install = (setup) => {
  const inst = installApp(setup);
  cleanups.push(() => inst.uninstall());
  return inst;
};

/** device-sim как «второе устройство» без GUI (S4 § 11.3); закрывается в конце. */
const sim = (opts) => {
  const d = deviceSim(opts);
  cleanups.push(() => d.close({ keep: o.keep }));
  return d;
};

/** Локальный mangadl-server S1 (временная БД); останавливается в конце. */
const server = async (opts) => {
  const srv = await startServer(opts);
  cleanups.push(() => srv.close({ keep: o.keep }));
  return srv;
};

let failed = null;
try {
  await run({ launch, install, deviceSim: sim, server, journal, mock, live: o.live, android: o.android });
} catch (e) {
  failed = e;
  console.error(`✘ ${e?.stack ?? e}`);
}
const ok =
  journal.write({
    mode: o.live ? "live" : "mock",
    error: failed ? String(failed?.stack ?? failed) : undefined,
    // хвост запросов к mock — при зависании видно, на чём встало
    mockHits: mock ? { total: mock.hits.length, last: mock.hits.slice(-12) } : undefined,
  }) &&
  !failed;
for (const app of journal.apps) await app.close({ keepHome: o.keep || !ok });
for (const c of cleanups.reverse()) await Promise.resolve(c()).catch((e) => console.error(`уборка: ${e.message}`));
await mock?.close();
console.log(`\n${ok ? "OK" : "ПРОВАЛ"} — отчёт: ${path.join(outDir, "report.md")}`);
if (!ok) {
  for (const a of journal.apps.filter((x) => x.home)) console.log(`данные экземпляра оставлены: ${a.home}`);
}
process.exit(ok ? 0 : 1);
