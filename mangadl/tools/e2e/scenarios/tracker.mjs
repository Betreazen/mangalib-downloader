// Серверный трекер S3 (спека §8.4) на уровне протокола: настоящий
// mangadl-server опрашивает mock-сайт стенда, устройство отслеживает тайтл
// через /v1/sync, слушает /v1/events. Mock выпускает главу → сервер пишет
// запись kind=tracker → SSE `records` → пулл отдаёт new = ["1-3"].
// Клиентские подсказки и уведомление (tracker_hints, S4) добавятся сюда,
// когда в приложении появится синк (mangadl-account, S1-04).
import { startMockServer } from "../lib/mock-server.mjs";

const VERSION = { "X-MangaDL-Version": "9.9.9" };

/** Читатель SSE: next(name, ms) — первое событие с этим именем. */
function sseReader(body) {
  const reader = body.getReader();
  const dec = new TextDecoder();
  let buf = "";
  const queue = [];
  const pump = (async () => {
    for (;;) {
      const { value, done } = await reader.read();
      if (done) return;
      buf += dec.decode(value, { stream: true });
      let i;
      while ((i = buf.indexOf("\n\n")) >= 0) {
        const frame = buf.slice(0, i);
        buf = buf.slice(i + 2);
        const ev = { event: "", data: "" };
        for (const line of frame.split("\n")) {
          if (line.startsWith("event:")) ev.event = line.slice(6).trim();
          else if (line.startsWith("data:")) ev.data = line.slice(5).trim();
          else if (line.startsWith(":")) ev.event = "ping";
        }
        queue.push(ev);
      }
    }
  })();
  return {
    async next(name, ms = 20_000) {
      const deadline = Date.now() + ms;
      for (;;) {
        const k = queue.findIndex((e) => e.event === name);
        if (k >= 0) return queue.splice(k, 1)[0];
        if (Date.now() > deadline) throw new Error(`нет события «${name}» за ${ms} мс`);
        await new Promise((r) => setTimeout(r, 100));
      }
    },
    close: () => reader.cancel().catch(() => {}),
    pump,
  };
}

export default async function tracker({ server, journal }) {
  const catalog = {
    titles: [
      {
        id: "trk-1",
        title: "Трекер E2E",
        chapters: [
          { number: "1", pages: 1 },
          { number: "2", pages: 1 },
        ],
      },
    ],
  };
  const site = await startMockServer({ catalog });
  const srv = await server({
    port: 8788,
    env: {
      MANGADL_E2E_MOCK: site.url,
      MANGADL_TRACKER_TICK_MS: "300",
      MANGADL_TRACKER_INTERVAL_MS: "1500",
      MANGADL_TRACKER_GAP_MS: "50",
    },
  });
  const uid = "0190e2e0-0000-7000-8000-000000000001";
  let token;
  let cursor = 0;
  const api = (path, init = {}) =>
    fetch(`${srv.url}${path}`, {
      ...init,
      headers: { Authorization: `Bearer ${token}`, ...VERSION, "Content-Type": "application/json", ...init.headers },
    });
  const sync = async (push = []) => {
    const r = await api("/v1/sync", { method: "POST", body: JSON.stringify({ cursor, push }) });
    if (!r.ok) throw new Error(`/v1/sync → ${r.status} ${await r.text()}`);
    const body = await r.json();
    cursor = body.cursor;
    return body.pull;
  };
  const trackerRec = (pull) => pull.find((r) => r.kind === "tracker" && r.scope === uid && r.key === "mock");

  let sse;
  await journal.step(
    "Устройство отслеживает тайтл mock-сайта",
    async () => {
      token = await srv.devSession("e2e-tracker@example.com", "e2e-pc");
      const now = Date.now();
      const rec = (kind, value) => ({ kind, scope: uid, key: "", value, updated_at: now, device: "e2e-pc" });
      await sync([
        rec("title", { title: "Трекер E2E", norm_title: "трекер e2e", sources: { mock: "trk-1" }, cover_url: "" }),
        rec("tracked", true),
      ]);
      const r = await api("/v1/events");
      if (!r.ok) throw new Error(`/v1/events → ${r.status}`);
      sse = sseReader(r.body);
      return { hello: JSON.parse((await sse.next("hello")).data) };
    },
    { shot: false },
  );

  await journal.step(
    "Первый опрос — базовая запись tracker без new",
    async () => {
      const ev = await sse.next("records");
      const v = trackerRec(await sync())?.value;
      if (!v || v.count !== 2 || v.new.length !== 0) throw new Error(`базовая запись: ${JSON.stringify(v)}`);
      return { event: JSON.parse(ev.data), value: v };
    },
    { shot: false },
  );

  await journal.step(
    "Сайт выпустил главу 3 → SSE → пулл отдаёт new",
    async () => {
      catalog.titles[0].chapters.push({ number: "3", pages: 1 });
      const ev = await sse.next("records");
      if (JSON.parse(ev.data).device !== "server") throw new Error(`событие не от сервера: ${ev.data}`);
      const v = trackerRec(await sync())?.value;
      if (!v || v.count !== 3 || JSON.stringify(v.new) !== '["1-3"]') throw new Error(`новая глава: ${JSON.stringify(v)}`);
      const polls = site.hits.filter((h) => h === "/manga/trk-1/chapters").length;
      return { value: v, polls };
    },
    { shot: false },
  );

  await journal.step(
    "Статус трекера и admin tracker",
    async () => {
      const st = await (await api("/v1/tracker/status")).json();
      if (st.sites.mock?.state !== "ok") throw new Error(`статус: ${JSON.stringify(st)}`);
      const report = await srv.admin("tracker");
      if (!/^mock\s+ok/m.test(report)) throw new Error(`admin tracker:\n${report}`);
      sse.close();
      return { status: st, report };
    },
    { shot: false },
  );
  await site.close();
}
