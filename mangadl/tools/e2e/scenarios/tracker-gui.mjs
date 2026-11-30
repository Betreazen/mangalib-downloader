// S3 сквозной: .exe + локальный mangadl-server + mock-сайт. Тайтл mock-сайта
// отслеживается в приложении (импорт v2 → синк), серверный трекер видит новую
// главу → SSE → приложение само синкается (без sync_now) → событие
// `tracker://hints` в WebView.
//
//   cargo build -p mangadl-server
//   node tools/e2e/build.mjs
//   node tools/e2e/run.mjs tracker-gui --port 9223
import fs from "node:fs";
import os from "node:os";
import path from "node:path";

import { startMockServer } from "../lib/mock-server.mjs";

const TITLE = "Трекер GUI E2E";

function assert(cond, msg) {
  if (!cond) throw new Error(msg);
}

const until = async (what, fn, ms = 30_000) => {
  const deadline = Date.now() + ms;
  for (;;) {
    const v = await fn();
    if (v) return v;
    if (Date.now() > deadline) throw new Error(`не дождались: ${what} (${ms / 1000} с)`);
    await new Promise((r) => setTimeout(r, 300));
  }
};

/** Дом с выполненным входом и тайтлом v2: manga.json (mock:trk-1) + tracked. */
function seedHome({ userId, token, server }) {
  const home = fs.mkdtempSync(path.join(os.tmpdir(), "mangadl-e2e-trk-"));
  const accounts = path.join(home, "app-data", "accounts");
  fs.mkdirSync(path.join(accounts, userId), { recursive: true });
  fs.writeFileSync(path.join(accounts, "last.json"), JSON.stringify({ user_id: userId, server }));
  fs.writeFileSync(path.join(accounts, userId, "device_id"), "e2e-trk-pc");
  fs.writeFileSync(path.join(accounts, userId, "session"), token);
  const dir = path.join(home, "MangaDL", "Library", TITLE);
  fs.mkdirSync(path.join(dir, "Том 1 Глава 1"), { recursive: true });
  fs.writeFileSync(path.join(dir, "Том 1 Глава 1", "001.png"), "x");
  const meta = { version: 1, title: TITLE, norm_title: TITLE.toLowerCase(), sources: { mock: "trk-1" } };
  fs.writeFileSync(path.join(dir, "manga.json"), JSON.stringify(meta));
  fs.writeFileSync(path.join(dir, "state.json"), JSON.stringify({ tracked: { value: true, updated_at: 1 } }));
  return home;
}

export default async function trackerGui({ server, launch, journal }) {
  const catalog = {
    titles: [{ id: "trk-1", title: TITLE, chapters: [{ number: "1", pages: 1 }, { number: "2", pages: 1 }] }],
  };
  const site = await startMockServer({ catalog });
  const srv = await server({
    // 8788 — порт S3; другой сессии — свой (иначе health ответит чужой сервер).
    port: Number(process.env.MANGADL_E2E_SERVER_PORT ?? 8788),
    env: {
      MANGADL_E2E_MOCK: site.url,
      MANGADL_TRACKER_TICK_MS: "300",
      MANGADL_TRACKER_INTERVAL_MS: "1500",
      MANGADL_TRACKER_GAP_MS: "50",
    },
  });
  const headers = (t) => ({ Authorization: `Bearer ${t}`, "X-MangaDL-Version": "99.0.0", "Content-Type": "application/json" });
  // Взгляд со стороны: отдельное «устройство» читает записи пользователя.
  const probe = await srv.devSession("e2e-trk-gui@example.com", "probe");
  const trackerRec = async () => {
    const r = await fetch(`${srv.url}/v1/sync`, { method: "POST", headers: headers(probe), body: '{"cursor":0,"push":[]}' });
    return (await r.json()).pull.find((x) => x.kind === "tracker" && x.key === "mock" && x.value);
  };

  const token = await srv.devSession("e2e-trk-gui@example.com", "pc");
  const meRes = await fetch(`${srv.url}/v1/me`, { headers: headers(token) });
  // 401 здесь = на порту чужой сервер (сессия создана в БД нашего, а отвечает другой).
  assert(meRes.ok, `/v1/me → ${meRes.status}: порт ${srv.url} занят другим сервером?`);
  const me = await meRes.json();
  assert(me.id, "/v1/me без id: " + JSON.stringify(me));
  const app = await launch({ home: seedHome({ userId: me.id, token, server: srv.url }), mockUrl: site.url, env: { MANGADL_SERVER: srv.url } });

  await journal.step("Вход восстановлен, тайтл mock-сайта импортирован как tracked", async () => {
    const st = await until("вход", async () => {
      const s = await app.invoke("auth_status");
      return s.signed_in && s;
    });
    await app.invoke("set_output_root", { outputRoot: app.outputRoot });
    const s = await app.invoke("import_v2_apply", { outputRoot: app.outputRoot, settings: null });
    assert(s.titles === 1, "импорт: " + JSON.stringify(s));
    await app.invoke("sync_now");
    await until("outbox пуст", async () => (await app.invoke("auth_status")).pending === 0);
    return { user: st.user?.id };
  });

  await journal.step("Слушатель tracker://hints в WebView", () =>
    app.page.evaluate(() => {
      window.__hints = [];
      const T = window.__TAURI_INTERNALS__;
      const handler = T.transformCallback((e) => window.__hints.push(e.payload));
      return T.invoke("plugin:event|listen", { event: "tracker://hints", target: { kind: "Any" }, handler });
    }),
  );

  await journal.step("Сервер: базовая запись tracker, приложение её увидело", async () => {
    const rec = await until("базовая запись", trackerRec);
    assert(rec.value.count === 2 && rec.value.new.length === 0, "база: " + JSON.stringify(rec.value));
    // Первая встреча записи должна быть отмечена до новой главы: здесь синк
    // явный (проверяется не он), путь новой главы ниже — без sync_now.
    const before = (await app.invoke("auth_status")).last_sync ?? 0;
    await app.invoke("sync_now");
    await until("синк после базы", async () => ((await app.invoke("auth_status")).last_sync ?? 0) > before);
    await new Promise((r) => setTimeout(r, 1000));
    const early = await app.page.evaluate(() => window.__hints.length);
    assert(early === 0, "базовая запись не должна давать подсказку: " + early);
    return { value: rec.value };
  });

  await journal.step("Сайт выпустил главу 3 → SSE → tracker://hints без sync_now", async () => {
    catalog.titles[0].chapters.push({ number: "3", pages: 1 });
    const hints = await until("подсказка", () => app.page.evaluate(() => (window.__hints.length ? window.__hints : null)));
    const h = hints.flat().find((x) => x.source_id === "mock");
    assert(h && h.manga_id === "trk-1" && JSON.stringify(h.new) === '["1-3"]', "подсказка: " + JSON.stringify(hints));
    return { hint: h };
  });

  await site.close();
}
