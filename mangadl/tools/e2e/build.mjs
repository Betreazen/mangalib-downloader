#!/usr/bin/env node
// Сборка exe для стенда: ui/dist → cargo build с вшитым фронтом → копия в
// target/e2e/. Копия нужна: гейт `cargo test`/`cargo build` без фичи
// перелинковывает target/debug/mangadl-tauri.exe в вариант, который грузит vite.
import { execSync } from "node:child_process";
import fs from "node:fs";
import path from "node:path";
import { MANGADL_ROOT, DEFAULT_BIN } from "./lib/app.mjs";

const sh = (cmd) => execSync(cmd, { cwd: MANGADL_ROOT, stdio: "inherit" });
sh("npm --prefix ui run build");
// touch lib.rs: правка только ui/ иначе не пересоберёт бинарь (CLAUDE.md, «Грабли»).
const lib = path.join(MANGADL_ROOT, "crates/mangadl-tauri/src/lib.rs");
fs.utimesSync(lib, new Date(), new Date());
sh(`cargo build -p mangadl-tauri --features tauri/custom-protocol ${process.argv.slice(2).join(" ")}`);
const release = process.argv.includes("--release");
const built = path.join(MANGADL_ROOT, `target/${release ? "release" : "debug"}/mangadl-tauri.exe`);
fs.mkdirSync(path.dirname(DEFAULT_BIN), { recursive: true });
fs.copyFileSync(built, DEFAULT_BIN);
console.log(`готово: ${DEFAULT_BIN}`);
