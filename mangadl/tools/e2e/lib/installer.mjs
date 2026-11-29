// E2E-сборка со своим identifier (S4 § 11.4): тихая установка NSIS во
// временную папку и удаление. Настоящая установка MangaDL не задевается:
// другой identifier → другая папка данных, AUMID, ключ удаления и автозапуска.
import { execFileSync, spawnSync } from "node:child_process";
import fs from "node:fs";
import os from "node:os";
import path from "node:path";

export const E2E_PRODUCT = "MangaDL E2E";
export const E2E_IDENTIFIER = "dev.mangadl.app.e2e";
const sleep = (ms) => new Promise((r) => setTimeout(r, ms));

/**
 * Тихая установка: `setup /S /D=<dir>`. NSIS требует /D последним и без
 * кавычек, поэтому аргументы идут как есть (путь во %TEMP% без пробелов).
 * → { dir, exe, uninstall() }
 */
export function installApp(setup, dir = fs.mkdtempSync(path.join(os.tmpdir(), "mangadl-e2e-inst-"))) {
  if (!fs.existsSync(setup)) throw new Error(`нет установщика ${setup}\nсобери: node tools/e2e/build.mjs --installer`);
  if (/\s/.test(dir)) throw new Error(`путь установки с пробелом не поддерживается NSIS /D: ${dir}`);
  const r = spawnSync(setup, ["/S", `/D=${dir}`], { windowsVerbatimArguments: true, timeout: 180_000 });
  if (r.status !== 0) throw new Error(`установщик вернул ${r.status}: ${r.stderr}`);
  const exe = fs
    .readdirSync(dir)
    .filter((f) => f.endsWith(".exe") && !/^uninstall/i.test(f))
    .map((f) => path.join(dir, f))[0];
  if (!exe) throw new Error(`после установки в ${dir} нет exe`);
  return { dir, exe, uninstall: () => uninstallApp(dir) };
}

/** Тихое удаление: `uninstall.exe /S _?=<dir>` — синхронно, без копии во %TEMP%. */
export async function uninstallApp(dir) {
  const un = path.join(dir, "uninstall.exe");
  if (fs.existsSync(un)) {
    spawnSync(un, ["/S", `_?=${dir}`], { windowsVerbatimArguments: true, timeout: 120_000 });
  }
  // Папки данных ТОЛЬКО E2E-идентификатора: Tauri заводит их при старте до
  // переопределений стенда. Настоящий dev.mangadl.app не трогаем.
  for (const base of [process.env.LOCALAPPDATA, process.env.APPDATA]) {
    if (base) fs.rmSync(path.join(base, E2E_IDENTIFIER), { recursive: true, force: true });
  }
  // С `_?=` деинсталлятор не удаляет сам себя и папку — добираем.
  for (let i = 0; i < 20; i++) {
    try {
      fs.rmSync(dir, { recursive: true, force: true });
      return;
    } catch {
      await sleep(500);
    }
  }
  throw new Error(`папка установки не удалилась: ${dir}`);
}

/** Есть ли запись «Программы и компоненты» для E2E-сборки (HKCU). */
export function isRegistered(product = E2E_PRODUCT) {
  try {
    execFileSync("reg", ["query", `HKCU\\Software\\Microsoft\\Windows\\CurrentVersion\\Uninstall\\${product}`], {
      stdio: "ignore",
    });
    return true;
  } catch {
    return false;
  }
}
