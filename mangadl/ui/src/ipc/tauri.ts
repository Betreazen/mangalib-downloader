// Настоящий адаптер: invoke/listen Tauri.
import { invoke } from "@tauri-apps/api/core";
import { listen } from "@tauri-apps/api/event";
import type { Adapter, Args, Cmd, Ret } from "./api";

// ponytail: S3/S4 ещё не дали этих команд — блоки на экранах скрыты (§ 5.4).
// Убрать имя отсюда, когда владелец добавит команду.
const MISSING = new Set<Cmd>(["tracker_feed", "inventory", "title_details", "history_remove", "set_tray", "set_autostart"]);

// Мост до склейки с S1 (§ 5.2): команду, которой ещё нет в бэкенде, отдаёт
// фейк — в dev-сборке и в сборке для E2E-стенда (VITE_S1_BRIDGE=1). В обычной
// прод-сборке ветка вырезается. Убирается на этапе F.
const BRIDGE = import.meta.env.DEV || import.meta.env.VITE_S1_BRIDGE === "1";
async function bridge<K extends Cmd>(cmd: K, args: Args<K>, err: unknown): Promise<Ret<K>> {
  if (!BRIDGE || !/not found/i.test(String(err))) throw err;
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
