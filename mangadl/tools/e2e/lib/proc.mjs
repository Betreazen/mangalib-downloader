// Живость и выход экземпляра без доступа к процессу: стенд (S5-03) прячет
// proc за shutdown, поэтому смотрим на CDP. Процесс умер = браузер отключился.
const sleep = (ms) => new Promise((r) => setTimeout(r, ms));

/** Отвечает ли приложение на IPC (с таймаутом). */
export async function alive(app, ms = 3000) {
  if (!app.browser.isConnected()) return false;
  return Promise.race([
    app.invoke("app_bootstrap").then(() => true, () => false),
    sleep(ms).then(() => false),
  ]);
}

/** Дождаться выхода процесса (CDP отключился), не дольше `ms`. */
export function waitExit(app, ms = 60_000) {
  if (!app.browser.isConnected()) return Promise.resolve();
  return Promise.race([
    new Promise((r) => app.browser.once("disconnected", r)),
    sleep(ms).then(() => {
      throw new Error(`процесс не завершился за ${ms} мс`);
    }),
  ]);
}
