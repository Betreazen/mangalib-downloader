// Гейт сборки (спека S2 § 5.2): фейковый IPC не попадает в dist/.
// Признак фейка — его папка вывода FAKE_ROOT (в бандле с экранированными «\\»).
// node e2e/no-fake.mjs [папка сборки]
import { readdirSync, readFileSync } from "node:fs";

const dir = `${process.argv[2] ?? "dist"}/assets`;
const bad = readdirSync(dir)
  .filter((f) => f.endsWith(".js"))
  .filter((f) => readFileSync(`${dir}/${f}`, "utf8").includes("kuro\\\\Downloads"));
if (bad.length) {
  console.error(`фейк попал в сборку: ${bad.join(", ")}`);
  process.exit(1);
}
console.log("dist без фейка — ок");
