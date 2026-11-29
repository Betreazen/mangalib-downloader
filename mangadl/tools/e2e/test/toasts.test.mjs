// Читалка базы уведомлений Windows: открывается на чтение, фильтрует по AUMID,
// FILETIME переводится в Date. Тостов не шлёт.
import assert from "node:assert/strict";
import fs from "node:fs";
import { test } from "node:test";
import { readToasts, WPN_DB } from "../lib/toasts.mjs";

test("wpndatabase.db читается, чужой AUMID — пусто", { skip: !fs.existsSync(WPN_DB) && "нет базы уведомлений" }, () => {
  assert.deepEqual(readToasts({ aumid: "dev.mangadl.app.e2e.nonexistent" }), []);
  const any = readToasts({ aumid: "Windows.SystemToast.LowDisk" });
  for (const t of any) {
    assert.ok(t.at instanceof Date && t.at.getFullYear() > 2000, "время тоста разобрано");
    assert.ok(Array.isArray(t.text));
  }
});
