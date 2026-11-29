// S4: 0.0.1 находит 0.0.2 на локальном сервере и ставит её (passive).
export default async function updater({ launch, journal }) {
  const app = await launch();
  await journal.step("Проверка находит 0.0.2", async () => {
    const s = await app.invoke("update_check");
    if (s.current !== "0.0.1" || s.available !== "0.0.2") throw new Error(JSON.stringify(s));
    return s;
  });
  await journal.step("Установка в один клик: процесс уходит под установщик", async () => {
    app.invoke("update_install").catch(() => {}); // страница умирает вместе с процессом
    await new Promise((r) => (app.proc.exitCode !== null ? r() : app.proc.once("exit", r)));
  });
}
