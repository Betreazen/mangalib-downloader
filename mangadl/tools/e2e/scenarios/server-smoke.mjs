// Локальный mangadl-server S1 под стендом: поднимается на временной БД,
// dev-сессия без Google, /v1/me узнаёт пользователя, 426 для старого клиента.
// Когда в клиенте появится вход/синк (S1, задачи 11+), сюда добавятся два
// экземпляра приложения с MANGADL_SERVER — синк между «устройствами».
export default async function serverSmoke({ server, journal }) {
  const srv = await server();
  const email = "e2e-user@example.com";

  let token;
  await journal.step(
    "Сервер поднялся, dev-сессия выдана",
    async () => {
      const health = await (await fetch(`${srv.url}/v1/health`)).json();
      token = await srv.devSession(email, "e2e-pc");
      if (!token) throw new Error("пустой токен dev-session");
      return { health }; // токен в журнал не пишем
    },
    { shot: false },
  );

  await journal.step(
    "/v1/me по сессии",
    async () => {
      const r = await fetch(`${srv.url}/v1/me`, {
        headers: { Authorization: `Bearer ${token}`, "X-MangaDL-Version": "9.9.9" },
      });
      if (!r.ok) throw new Error(`/v1/me → ${r.status} ${await r.text()}`);
      const me = await r.json();
      if (me.email !== email) throw new Error(`не тот пользователь: ${JSON.stringify(me)}`);
      return me;
    },
    { shot: false },
  );

  await journal.step(
    "Без сессии — 401",
    async () => {
      const r = await fetch(`${srv.url}/v1/me`, { headers: { "X-MangaDL-Version": "9.9.9" } });
      if (r.status !== 401) throw new Error(`ждали 401, пришло ${r.status}`);
    },
    { shot: false },
  );
}
