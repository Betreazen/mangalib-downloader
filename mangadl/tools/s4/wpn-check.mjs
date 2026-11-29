// Ищет тост с текстом у обработчика AUMID в базе уведомлений Windows
// (спека S4 §11.4). Базу держит служба уведомлений, поэтому читаем копию.
// node wpn-check.mjs <AUMID> <текст> [секунд=20]; код выхода 0 = найден.
import { DatabaseSync } from "node:sqlite";
import fs from "node:fs";
import os from "node:os";
import path from "node:path";

const [aumid, text, secs = "20"] = process.argv.slice(2);
const src = path.join(process.env.LOCALAPPDATA, "Microsoft/Windows/Notifications/wpndatabase.db");
const deadline = Date.now() + Number(secs) * 1000;
for (;;) {
  const dir = fs.mkdtempSync(path.join(os.tmpdir(), "wpn-"));
  for (const ext of ["", "-wal", "-shm"]) {
    if (fs.existsSync(src + ext)) fs.copyFileSync(src + ext, path.join(dir, `wpn.db${ext}`));
  }
  const db = new DatabaseSync(path.join(dir, "wpn.db"));
  const rows = db
    .prepare(
      `SELECT CAST(n.Payload AS TEXT) AS p FROM Notification n
       JOIN NotificationHandler h ON h.RecordId = n.HandlerId WHERE h.PrimaryId = ?`,
    )
    .all(aumid);
  db.close();
  fs.rmSync(dir, { recursive: true, force: true });
  if (rows.some((r) => String(r.p).includes(text))) {
    console.log(`OK: тост «${text}» у ${aumid}`);
    process.exit(0);
  }
  if (Date.now() > deadline) {
    console.error(`нет тоста «${text}» у ${aumid} (тостов у обработчика: ${rows.length})`);
    process.exit(1);
  }
  await new Promise((r) => setTimeout(r, 1000));
}
