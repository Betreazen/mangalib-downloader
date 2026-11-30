// S4: подпись не сходится → установка отказана, приложение живо.
import { alive } from "../lib/proc.mjs";

export default async function updaterBadsig({ launch, journal }) {
  const app = await launch();
  await journal.step("Битая подпись отвергается", async () => {
    const s = await app.invoke("update_check");
    if (s.available !== "0.0.2") throw new Error(JSON.stringify(s));
    const err = await app.invoke("update_install").then(() => null, (e) => String(e));
    if (!err || !/подпис|signature/i.test(err)) throw new Error(`ждали отказ подписи, получили: ${err}`);
    if (!(await alive(app))) throw new Error("приложение не отвечает после отказа");
    return { err };
  });
}
