// Общие шаги сценариев на React-UI (S2). Селекторы — роли и подписи
// (getByRole/getByLabel), а не классы: вёрстка меняется, доступность — нет.
// Мобильная раскладка (нижние вкладки) появится в S5 — тогда `go` расширится.

import fs from "node:fs";
import os from "node:os";
import path from "node:path";

export const MOCK_TITLE = "Тестовая манга E2E";
/** Раздел «Моё» (библиотека + кабинет v2). */
export const LIBRARY = /Моё/;

/** Приложение загрузилось: каркас с разделами ИЛИ онбординг (без входа —
 * экран «Войди, чтобы начать»). Для install/plugin: им вход не нужен. */
export async function waitReady(app, timeout = 30_000) {
  const shell = app.page.getByRole("navigation", { name: "Разделы" });
  const onboarding = app.page.getByRole("heading", { name: /Войди, чтобы начать|Как тебя подписывать/ });
  await shell.or(onboarding).first().waitFor({ timeout });
}

/** Каркас после входа: сайдбар с разделами. */
export async function waitShell(app, timeout = 30_000) {
  await app.page.getByRole("navigation", { name: "Разделы" }).waitFor({ timeout });
}

/** Раздел из сайдбара; «Настройки» — через аватар. */
export async function go(app, name) {
  if (String(name).includes("Настройки")) {
    return app.page.getByRole("complementary").getByRole("link", { name: /ПК ·/ }).click();
  }
  await app.page.getByRole("navigation", { name: "Разделы" }).getByRole("link", { name }).click();
}

/** Числа чипов итога: «готово 2», «пропущено 2», «платных 1» (нули скрыты). */
async function chips(item) {
  const text = await item.innerText();
  const num = (label) => Number(new RegExp(`${label} (\\d+)`).exec(text)?.[1] ?? 0);
  return { done: num("готово"), skipped: num("пропущено"), locked: num("платных"), text };
}

/**
 * Поиск → тайтл → «Скачать всё» → ждать итог в панели загрузок. `nth` — какой
 * это по счёту завершённый джоб в сессии (свежий сверху). → числа отчёта.
 */
export async function downloadAll(app, { query = "тестовая", title = MOCK_TITLE, nth = 1, timeout } = {}) {
  // Эмулятор: туннель adb reverse изредка «глотает» запрос — ядро рвёт его по
  // read/connect-таймауту (30 с) и повторяет. Ждём с запасом на один ретрай (S5).
  timeout ??= app.platform === "android" ? 180_000 : 60_000;
  await go(app, /Поиск/);
  const field = app.page.getByLabel("Найти мангу");
  await field.fill(query);
  await field.press("Enter");
  await app.page.getByRole("link", { name: new RegExp(title) }).first().click();
  await app.page.getByRole("heading", { level: 1, name: title }).waitFor();
  const all = app.page.getByRole("button", { name: /Скачать всё · \d+ гл\./ });
  await all.waitFor({ timeout: 30_000 });
  await all.click();
  const sheet = app.page.getByRole("dialog", { name: "Загрузки" });
  const done = sheet.getByRole("region", { name: "Готово за сессию" }).locator(":scope > ul > li");
  await done.nth(nth - 1).waitFor({ timeout });
  const r = await chips(done.first());
  if (/ошибка/.test(r.text)) throw new Error(`джоб с ошибкой: ${r.text}`);
  await sheet.getByRole("button", { name: "Закрыть" }).click();
  return r;
}

/** Моё → тайтл → «Читать»/«Продолжить» → первая картинка загрузилась. */
export async function openReader(app, title = MOCK_TITLE) {
  await go(app, LIBRARY);
  await app.page.getByRole("link", { name: new RegExp(title) }).first().click();
  await app.page.getByRole("link", { name: /▶ (Читать с начала|Продолжить)/ }).click();
  const img = app.page.getByRole("img", { name: /^стр\. \d+$/ }).first();
  await img.waitFor();
  await app.page.waitForFunction((el) => el.complete && el.naturalWidth > 0, await img.elementHandle());
}

// ---- Вход без Google (S1 dev-session) ----


/** Файлы дома с уже выполненным входом (раскладка S1: accounts/last.json + session). */
function seedFiles({ userId, deviceId, token, server }) {
  return {
    "app-data/accounts/last.json": JSON.stringify({ user_id: userId, server }),
    [`app-data/accounts/${userId}/device_id`]: deviceId,
    [`app-data/accounts/${userId}/session`]: token,
  };
}

/** Дом экземпляра на ПК с уже выполненным входом. */
function seedHome(who) {
  const home = fs.mkdtempSync(path.join(os.tmpdir(), "mangadl-e2e-s2-"));
  for (const [rel, content] of Object.entries(seedFiles(who))) {
    fs.mkdirSync(path.dirname(path.join(home, rel)), { recursive: true });
    fs.writeFileSync(path.join(home, rel), content);
  }
  return home;
}

/**
 * Локальный mangadl-server стенда + dev-session + ник → вошедший экземпляр
 * на Главной (без онбординга). → { app, srv, email, home, env, deviceId } — `home` и `env`
 * нужны для перезапуска того же «устройства».
 */
export async function launchSignedIn({ launch, server, android }, { name = "e2e-pc", nick = "e2e", srv: given, email: givenEmail, port = 8791, env: extraEnv = {}, ...opts } = {}) {
  // srv/email — второе «устройство» того же пользователя на том же сервере.
  // port: локальный сервер своей сессии (ORCHESTRATION.md; 8791 — S2).
  const srv = given ?? (await server({ port }));
  const email = givenEmail ?? `${name}@example.com`;
  const token = await srv.devSession(email, name);
  const r = await fetch(`${srv.url}/v1/me`, { headers: { authorization: `Bearer ${token}`, "x-mangadl-version": "99.0.0" } });
  if (!r.ok) throw new Error(`/v1/me → ${r.status}`);
  const me = await r.json();
  // Android (S5-09): ник ставим на сервере до запуска — тогда окно получает его
  // синком (auth://nick) без page.reload(): reload посреди IPC теряет ответы
  // Tauri, на Android они приходят через eval («reading 'runCallback'»).
  if (android && !me.nick && nick) {
    const nr = await fetch(`${srv.url}/v1/me/nick`, {
      method: "PUT",
      headers: { authorization: `Bearer ${token}`, "x-mangadl-version": "99.0.0", "content-type": "application/json" },
      body: JSON.stringify({ nick }),
    });
    if (!nr.ok) throw new Error(`/v1/me/nick → ${nr.status}`);
    me.nick = nick;
  }
  // id устройства — серверный (dev-session заводит uuid), как при настоящем входе;
  // иначе инвентарь подписан id, которого нет в /v1/devices.
  const dr = await fetch(`${srv.url}/v1/devices`, { headers: { authorization: `Bearer ${token}`, "x-mangadl-version": "99.0.0" } });
  if (!dr.ok) throw new Error(`/v1/devices → ${dr.status}`);
  const deviceId = (await dr.json()).find((d) => d.current)?.id;
  if (!deviceId) throw new Error("dev-session: нет текущего устройства в /v1/devices");
  // extraEnv — доп. переменные процесса (обновления на стенде и т.п.), не затирая MANGADL_SERVER.
  const env = { MANGADL_SERVER: srv.url, ...extraEnv };
  let home = null;
  let app;
  if (android) {
    // Эмулятор (S5): тот же засеянный дом, но в песочнице приложения (run-as);
    // MANGADL_SERVER на 127.0.0.1 стенд пробрасывает adb reverse.
    app = await launch({ seed: seedFiles({ userId: me.id, deviceId, token, server: srv.url }), env, ...opts });
  } else {
    home = seedHome({ userId: me.id, deviceId, token, server: srv.url });
    app = await launch({ home, env, ...opts });
  }
  // nick: null — оставить без ника (сценарий онбординга).
  if (!me.nick && nick) {
    await app.invoke("set_nick", { nick });
    await app.page.reload();
  } else if (me.nick) {
    // Засеянный дом не знает ник: его приносит первый синк (S1-05, auth://nick).
    await app.invoke("sync_now");
    const deadline = Date.now() + 20_000;
    while (!(await app.invoke("auth_status")).nick) {
      if (Date.now() > deadline) throw new Error("ник не пришёл синком за 20 с");
      await new Promise((r) => setTimeout(r, 300));
    }
    // Окно стартовало без ника и стоит на онбординге — открыть заново с ником
    // (на Android React сам перечитывает вход по auth://nick).
    if (!android) await app.page.reload();
  }
  if (me.nick || nick) {
    try {
      await waitShell(app);
    } catch (e) {
      // Диагностика для отчёта: где застряли и что думает бэкенд о входе.
      const st = await app.invoke("auth_status").catch((x) => String(x));
      const shot = path.join(home, "launch-fail.png");
      await app.page.screenshot({ path: shot }).catch(() => {});
      throw new Error(`каркас не появился: url=${app.page.url()} auth=${JSON.stringify(st)} (снимок: ${shot})\n${e.message}`);
    }
  }
  return { app, srv, email, home, env, deviceId };
}
