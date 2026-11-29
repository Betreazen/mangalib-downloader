#!/usr/bin/env node
// Сборка для стенда.
//   node build.mjs                      exe с вшитым фронтом → target/e2e/mangadl-tauri.exe
//   node build.mjs --release            то же, release-профиль
//   node build.mjs --installer [--version 0.0.2]
//        NSIS-установщик E2E-сборки (identifier dev.mangadl.app.e2e, «MangaDL E2E»;
//        e2e.conf.json) → target/e2e/MangaDL-E2E-<версия>-setup.exe
// Копии нужны: гейт `cargo test`/`cargo build` без фичи перелинковывает
// target/debug/mangadl-tauri.exe в вариант, который грузит vite.
import { execSync } from "node:child_process";
import fs from "node:fs";
import os from "node:os";
import path from "node:path";
import { parseArgs } from "node:util";
import { MANGADL_ROOT, DEFAULT_BIN } from "./lib/app.mjs";

const { values: o } = parseArgs({
  options: {
    release: { type: "boolean", default: false },
    installer: { type: "boolean", default: false },
    version: { type: "string" },
  },
});
const sh = (cmd, cwd = MANGADL_ROOT) => execSync(cmd, { cwd, stdio: "inherit", env: { CARGO_BUILD_JOBS: "4", ...process.env } });
const OUT = path.dirname(DEFAULT_BIN);
fs.mkdirSync(OUT, { recursive: true });

if (o.installer) {
  // Патч конфига Tauri: свой identifier/имя (+ версия для тестов updater S4).
  const conf = JSON.parse(fs.readFileSync(new URL("./e2e.conf.json", import.meta.url), "utf8"));
  if (o.version) conf.version = o.version;
  const confPath = path.join(fs.mkdtempSync(path.join(os.tmpdir(), "mangadl-e2e-conf-")), "e2e.conf.json");
  fs.writeFileSync(confPath, JSON.stringify(conf));
  // cargo tauri build сам собирает фронт (beforeBuildCommand) и ставит custom-protocol.
  try {
    sh(`cargo tauri build -c "${confPath}" --bundles nsis`, path.join(MANGADL_ROOT, "crates/mangadl-tauri"));
  } finally {
    fs.rmSync(path.dirname(confPath), { recursive: true, force: true });
  }
  const dir = path.join(MANGADL_ROOT, "target/release/bundle/nsis");
  const setup = fs
    .readdirSync(dir)
    .filter((f) => f.startsWith(conf.productName) && f.endsWith("-setup.exe"))
    .map((f) => path.join(dir, f))
    .sort((a, b) => fs.statSync(b).mtimeMs - fs.statSync(a).mtimeMs)[0];
  const version = o.version ?? setup.match(/_([\d.]+)_/)?.[1] ?? "dev";
  const dest = path.join(OUT, `MangaDL-E2E-${version}-setup.exe`);
  fs.copyFileSync(setup, dest);
  console.log(`готово: ${dest}`);
} else {
  sh("npm --prefix ui run build");
  // touch lib.rs: правка только ui/ иначе не пересоберёт бинарь (CLAUDE.md, «Грабли»).
  const lib = path.join(MANGADL_ROOT, "crates/mangadl-tauri/src/lib.rs");
  fs.utimesSync(lib, new Date(), new Date());
  sh(`cargo build -p mangadl-tauri --features tauri/custom-protocol${o.release ? " --release" : ""}`);
  fs.copyFileSync(path.join(MANGADL_ROOT, `target/${o.release ? "release" : "debug"}/mangadl-tauri.exe`), DEFAULT_BIN);
  console.log(`готово: ${DEFAULT_BIN}`);
}
