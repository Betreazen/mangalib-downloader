#!/usr/bin/env node
// APK для стенда на эмуляторе: scripts/android-apk.sh x86_64 build с фичами
// devtools (e2e.env, QA) + tauri/devtools (отладка WebView по CDP в release-профиле)
// → target/e2e/mangadl-x86_64.apk.
//   node build-android.mjs [aarch64]
import { execFileSync } from "node:child_process";
import fs from "node:fs";
import path from "node:path";
import { MANGADL_ROOT } from "./lib/app.mjs";

const arch = process.argv[2] ?? "x86_64";
const out = arch === "aarch64" ? "arm64" : arch;
const bash = process.env.BASH ?? "bash";
execFileSync(bash, ["scripts/android-apk.sh", arch, "build"], {
  cwd: MANGADL_ROOT,
  stdio: "inherit",
  env: {
    CARGO_BUILD_JOBS: "4",
    PROFILE: "release", // debug-.so раздувает APK до сотен МБ (ANDROID-BUILD.md)
    ...process.env,
    EXTRA_FEATURES: "devtools,tauri/devtools",
    // свой target, чтобы не делить C:/mdlt с другими checkout'ами
    CARGO_TARGET_DIR: process.env.CARGO_TARGET_DIR ?? "C:/mdlt-e2e",
  },
});
const apk = path.join(MANGADL_ROOT, `crates/mangadl-tauri/gen/android/app/build/outputs/apk/${out}/debug/app-${out}-debug.apk`);
const dest = path.join(MANGADL_ROOT, `target/e2e/mangadl-${arch}.apk`);
fs.mkdirSync(path.dirname(dest), { recursive: true });
fs.copyFileSync(apk, dest);
console.log(`готово: ${dest}`);
