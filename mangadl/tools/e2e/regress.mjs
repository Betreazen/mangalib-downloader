#!/usr/bin/env node
// Регрессия стенда одной командой: сценарии по очереди, сводка, код выхода
// 1 при любом провале. Для проверки перед слиянием в v3.
//   node tools/e2e/regress.mjs                 # набор ПК
//   node tools/e2e/regress.mjs --android       # набор эмулятора
//   node tools/e2e/regress.mjs smoke tray …    # свой список (флаги run.mjs — после --)
import { spawnSync } from "node:child_process";
import path from "node:path";
import { fileURLToPath } from "node:url";

const HERE = path.dirname(fileURLToPath(import.meta.url));
const argv = process.argv.slice(2);
const android = argv.includes("--android");
const dd = argv.indexOf("--");
const extra = dd >= 0 ? argv.slice(dd + 1) : [];
const named = (dd >= 0 ? argv.slice(0, dd) : argv).filter((a) => !a.startsWith("--"));

// Порт: у каждого набора свой CDP, сценарии S4 — на 9224 (как в их README).
const PC = [["smoke"], ["v2-regression"], ["server-smoke"], ["plugin"], ["tray", "--port", "9224"]];
const ANDROID = [["smoke"], ["plugin"], ["storage"], ["download-bg"], ["mobile-audit"], ["phone-events"]].map((s) => [...s, "--android"]);
const plan = named.length ? named.map((n) => [n]) : android ? ANDROID : PC;

const rows = [];
let first = true;
for (const [name, ...flags] of plan) {
  // APK ставится один раз — первым сценарием набора эмулятора.
  const args = [path.join(HERE, "run.mjs"), name, ...flags, ...extra];
  if (android && !first && !args.includes("--no-install")) args.push("--no-install");
  first = false;
  const t0 = Date.now();
  const r = spawnSync(process.execPath, args, { encoding: "utf8", timeout: 900_000 });
  const out = `${r.stdout}\n${r.stderr}`;
  rows.push({
    name,
    ok: r.status === 0,
    sec: Math.round((Date.now() - t0) / 1000),
    report: out.match(/отчёт: (.+report\.md)/)?.[1] ?? "",
  });
  console.log(`${r.status === 0 ? "✔" : "✘"} ${name} (${rows.at(-1).sec} с)`);
}
const bad = rows.filter((r) => !r.ok);
console.log(`\n${rows.length - bad.length}/${rows.length} OK`);
for (const r of bad) console.log(`✘ ${r.name}: ${r.report}`);
process.exit(bad.length ? 1 : 0);
