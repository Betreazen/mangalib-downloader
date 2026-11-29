#!/usr/bin/env node
// Раннер E2E-сценариев: node run.mjs <сценарий> [опции]. Справка — README.md.
import fs from "node:fs";
import path from "node:path";
import { parseArgs } from "node:util";
import { fileURLToPath, pathToFileURL } from "node:url";
import { launchApp, DEFAULT_BIN } from "./lib/app.mjs";
import { Journal } from "./lib/journal.mjs";
import { startMockServer } from "./lib/mock-server.mjs";

const { values: o, positionals } = parseArgs({
  allowPositionals: true,
  options: {
    port: { type: "string", default: process.env.MANGADL_E2E_CDP_PORT ?? "9225" },
    bin: { type: "string", default: process.env.MANGADL_E2E_BIN ?? DEFAULT_BIN },
    live: { type: "boolean", default: false },
    keep: { type: "boolean", default: false },
    out: { type: "string" },
  },
});
const scenario = positionals[0];
if (!scenario) {
  const list = fs.readdirSync(new URL("./scenarios/", import.meta.url)).map((f) => f.replace(/\.mjs$/, ""));
  console.error(`использование: node run.mjs <сценарий> [--port 9225] [--bin exe] [--live] [--keep]\nсценарии: ${list.join(", ")}`);
  process.exit(2);
}
const file = fs.existsSync(scenario) ? path.resolve(scenario) : fileURLToPath(new URL(`./scenarios/${scenario}.mjs`, import.meta.url));
const { default: run } = await import(pathToFileURL(file).href);

const cdpPort = Number(o.port);
const stamp = new Date().toISOString().replace(/[:.]/g, "-").slice(0, 19);
const HERE = path.dirname(fileURLToPath(import.meta.url));
const outDir = path.resolve(o.out ?? path.join(HERE, "out", `${path.basename(scenario, ".mjs")}-${cdpPort}-${stamp}`));
const journal = new Journal(outDir, scenario);
const mock = o.live ? null : await startMockServer();

/**
 * Запуск экземпляра. Первый — порт `--port`; «второе устройство» —
 * launch({ device: 2 }) → порт + 1000 и своя папка данных.
 */
const launch = async ({ device = journal.apps.length + 1, ...rest } = {}) => {
  const app = await launchApp({
    cdpPort: cdpPort + (device - 1) * 1000,
    bin: o.bin,
    mockUrl: mock?.url,
    ...rest,
  });
  journal.apps.push(app);
  return app;
};

let failed = null;
try {
  await run({ launch, journal, mock, live: o.live });
} catch (e) {
  failed = e;
  console.error(`✘ ${e?.stack ?? e}`);
}
const ok = journal.write({ mode: o.live ? "live" : "mock", error: failed ? String(failed?.stack ?? failed) : undefined }) && !failed;
for (const app of journal.apps) await app.close({ keepHome: o.keep || !ok });
await mock?.close();
console.log(`\n${ok ? "OK" : "ПРОВАЛ"} — отчёт: ${path.join(outDir, "report.md")}`);
if (!ok) {
  for (const a of journal.apps) console.log(`данные экземпляра оставлены: ${a.home}`);
}
process.exit(ok ? 0 : 1);
