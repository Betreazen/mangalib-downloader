import { expect, it } from "vitest";
import { createWakeLock } from "./wakeLock";

it("держит замок, пока есть задача, и берёт заново после возврата во вкладку", async () => {
  const log: string[] = [];
  const nav = { wakeLock: { request: async () => (log.push("take"), { release: async () => void log.push("release") }) } };
  const w = createWakeLock(nav);
  w.set(true);
  await Promise.resolve();
  w.set(true); // повторно — не берёт второй замок
  await Promise.resolve();
  w.onVisible();
  await Promise.resolve();
  w.set(false);
  expect(log).toEqual(["take", "take", "release"]);
  w.onVisible(); // задачи нет — не берёт
  await Promise.resolve();
  expect(log).toHaveLength(3);
});

it("без Wake Lock API молча ничего не делает", () => {
  const w = createWakeLock({});
  expect(() => w.set(true)).not.toThrow();
});
