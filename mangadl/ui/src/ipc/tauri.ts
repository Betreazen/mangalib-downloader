// Настоящий адаптер: invoke/listen Tauri.
import { invoke } from "@tauri-apps/api/core";
import { listen } from "@tauri-apps/api/event";
import type { Adapter, Args, Cmd, Ret } from "./api";

// ponytail: S3/S4 ещё не дали этих команд — блоки на экранах скрыты (§ 5.4).
// Убрать имя отсюда, когда владелец добавит команду.
const MISSING = new Set<Cmd>(["tracker_feed", "inventory"]);

// Мост до склейки с S1 (§ 5.2): в dev-сборке команду, которой ещё нет в
// бэкенде, отдаёт фейк. В прод-сборке ветка вырезается (import.meta.env.DEV).
async function bridge<K extends Cmd>(cmd: K, args: Args<K>, err: unknown): Promise<Ret<K>> {
  if (!import.meta.env.DEV || !/not found/i.test(String(err))) throw err;
  console.warn(`[ipc] ${cmd}: нет в бэкенде, отвечает фейк`);
  const { fakeAdapter } = await import("./fake");
  return fakeAdapter.call(cmd, args);
}

export const tauriAdapter: Adapter = {
  async call(cmd, args) {
    try {
      return await invoke(cmd, (args ?? {}) as Record<string, unknown>);
    } catch (e) {
      return bridge(cmd, args, e);
    }
  },
  on(event, fn) {
    const off = listen(event, (e) => fn(e.payload as never));
    return () => void off.then((f) => f());
  },
  has: (cmd) => !MISSING.has(cmd),
};
