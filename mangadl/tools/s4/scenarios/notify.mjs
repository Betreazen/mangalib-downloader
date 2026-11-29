// S4: тост доходит до Windows (установленная E2E-сборка, AUMID с ярлыком).
import { execFileSync } from "node:child_process";
import path from "node:path";
import { fileURLToPath } from "node:url";

const HERE = path.dirname(fileURLToPath(import.meta.url));

export default async function notify({ launch, journal }) {
  const app = await launch();
  const token = `E2E-${Date.now()}`;
  await journal.step("notify_show → запись в базе уведомлений", async () => {
    await app.invoke("notify_show", { note: { title: "MangaDL E2E", body: token } });
    execFileSync("node", [path.join(HERE, "../wpn-check.mjs"), "dev.mangadl.app.e2e", token, "20"], {
      stdio: "inherit",
    });
  });
}
