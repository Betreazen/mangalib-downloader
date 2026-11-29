// S4: тост доходит до Windows (установленная E2E-сборка, AUMID с ярлыком).
// Проверка — по базе уведомлений Windows (lib/toasts.mjs).
import { waitToast, E2E_AUMID } from "../lib/toasts.mjs";

export default async function notify({ launch, journal }) {
  const app = await launch();
  const token = `E2E-${Date.now()}`;
  await journal.step("notify_show → запись в базе уведомлений", async () => {
    const since = Date.now() - 1000;
    await app.invoke("notify_show", { note: { title: "MangaDL E2E", body: token } });
    const t = await waitToast({ aumid: E2E_AUMID, text: token, since }, 20_000);
    return { at: t.at.toISOString(), text: t.text };
  });
}
