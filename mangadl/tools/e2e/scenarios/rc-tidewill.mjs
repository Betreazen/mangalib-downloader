// Релиз-кандидат против боевого сервера tidewill БЕЗ входа (S1, задача «РК»):
// релизная сборка (--no-default-features) стартует, видит сервер и не падает.
// Вход через Google здесь не делается и браузер не открывается: это шаг
// пользователя (docs/v3/S1-SIM.md, «Приёмка на tidewill»).
//
//   pwsh tools/e2e/release-rc.ps1          # соберёт, поставит и прогонит
//   node tools/e2e/run.mjs rc-tidewill --bin <установленный exe> --port 9221
const TIDEWILL = "https://193-181-219-218.sslip.io";
const SERVER = process.env.MANGADL_RC_SERVER ?? TIDEWILL;
// Пустые значения перекрывают унаследованные env: сервер и Google client ID
// должны быть ВШИТЫ в релиз (0.3.0 вышел без них — стенд передавал env).
const NO_ENV = { MANGADL_SERVER: "", MANGADL_GOOGLE_CLIENT_ID: "", MANGADL_GOOGLE_CLIENT_SECRET: "" };

function assert(cond, msg) {
  if (!cond) throw new Error(msg);
}

async function notSignedIn(app, cmd, args) {
  try {
    await app.invoke(cmd, args);
  } catch (e) {
    const msg = String(e?.message ?? e);
    assert(msg.includes("not_signed_in"), `${cmd}: ждали not_signed_in, а не «${msg}»`);
    return;
  }
  throw new Error(`${cmd} без входа ответил успехом`);
}

export default async function ({ launch, journal }) {
  await journal.step("Сервер отвечает с этой машины", async () => {
    const h = await (await fetch(`${SERVER}/v1/health`)).json();
    assert(h.version && h.min_client, "health: " + JSON.stringify(h));
    return h;
  });

  const app = await launch({ env: NO_ENV });

  await journal.step("Релизная сборка: без devtools, реестр источников на месте", async () => {
    const b = await app.invoke("app_bootstrap");
    assert(b.devtools === false, "devtools в релизе: " + b.devtools);
    assert(b.desktop === true && b.sources.length > 0, "bootstrap: " + JSON.stringify(b).slice(0, 200));
  });

  await journal.step("Без env: сервер и Google client ID вшиты в сборку", async () => {
    const st = await app.invoke("auth_status");
    assert(st.signed_in === false, JSON.stringify(st));
    assert(st.server === TIDEWILL && st.server_source === "built",
      `сервер не вшит (release.ps1 без MANGADL_SERVER?): ${st.server} [${st.server_source}]`);
    assert(st.google_configured === true, "Google client ID не вшит (release.ps1 без MANGADL_GOOGLE_CLIENT_ID?)");
    return { server: st.server, source: st.server_source, google: st.google_configured };
  });

  await journal.step("Команды аккаунта без входа → not_signed_in", async () => {
    await notSignedIn(app, "settings_get");
    await notSignedIn(app, "history_list", { kind: "search" });
    await notSignedIn(app, "nick_check", { nick: "Луффи" });
    await notSignedIn(app, "sync_now");
  });

  await journal.step("Без входа работают v2-пути: токены, сводка импорта, состояние", async () => {
    const src = await app.invoke("token_sources");
    assert(Array.isArray(src) && src.length > 0, "token_sources: " + JSON.stringify(src));
    assert(src.every((s) => ["personal", "master", "none"].includes(s.origin)), "origin");
    const scan = await app.invoke("import_v2_scan", { outputRoot: app.outputRoot, settings: null });
    assert(scan.titles === 0 && typeof scan.path === "string", "scan: " + JSON.stringify(scan));
    assert((await app.invoke("list_tokens")).length === 0, "list_tokens в чистом доме");
  });

  await journal.step("Обновления: проверка ходит на tidewill и не роняет приложение", async () => {
    const u = await app.invoke("update_check");
    assert(u.configured === true, "updater не настроен: " + JSON.stringify(u));
    assert(typeof u.current === "string" && u.current.length > 0, "версия: " + JSON.stringify(u));
    // Каталог релизов на tidewill может быть пуст: тогда error — текст, но не паника.
    return u;
  });

  await journal.step("Окно живо, ошибок страницы нет", async () => {
    assert((await app.invoke("auth_status")).signed_in === false, "IPC после всех шагов");
    assert(app.errors.length === 0, "ошибки страницы: " + JSON.stringify(app.errors));
  });
}
