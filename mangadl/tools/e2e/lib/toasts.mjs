// Проверка тостов Windows по базе уведомлений (S4 § 11.4): надёжнее, чем
// ловить окно тоста. База — SQLite самой Windows, читаем только на чтение.
import path from "node:path";
import { DatabaseSync } from "node:sqlite";

export const WPN_DB = path.join(
  process.env.LOCALAPPDATA ?? "",
  "Microsoft/Windows/Notifications/wpndatabase.db",
);
export const E2E_AUMID = "dev.mangadl.app.e2e";

/**
 * Тосты обработчика `aumid` (AppUserModelID = identifier сборки), пришедшие
 * не раньше `since` (unix мс). `text` — подстрока в XML тоста.
 * → [{ at: Date, xml, text: [строки <text>] }], свежие первыми.
 */
export function readToasts({ aumid = E2E_AUMID, since = 0, text = "" } = {}) {
  const db = new DatabaseSync(WPN_DB, { readOnly: true });
  try {
    // ArrivalTime — FILETIME (100 нс с 1601), в JS-число не влезает: переводим в SQL.
    const ms = "(n.ArrivalTime / 10000 - 11644473600000)";
    const rows = db
      .prepare(
        `select ${ms} as at, cast(n.Payload as text) as xml
           from Notification n join NotificationHandler h on h.RecordId = n.HandlerId
          where h.PrimaryId = ? and n.Type = 'toast' and ${ms} >= ?
          order by n.ArrivalTime desc`,
      )
      .all(aumid, since);
    return rows
      .filter((r) => !text || r.xml.includes(text))
      .map((r) => ({
        at: new Date(r.at),
        xml: r.xml,
        text: [...r.xml.matchAll(/<text[^>]*>([^<]*)<\/text>/g)].map((m) => m[1]),
      }));
  } finally {
    db.close();
  }
}

/** Дождаться тоста (Windows пишет в базу не мгновенно). */
export async function waitToast(opts, timeoutMs = 15_000) {
  const deadline = Date.now() + timeoutMs;
  for (;;) {
    const found = readToasts(opts);
    if (found.length) return found[0];
    if (Date.now() > deadline) {
      throw new Error(`тост ${JSON.stringify(opts.text ?? "")} от ${opts.aumid ?? E2E_AUMID} не пришёл за ${timeoutMs} мс`);
    }
    await new Promise((r) => setTimeout(r, 500));
  }
}
