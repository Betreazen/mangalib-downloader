// Настоящий адаптер: invoke/listen Tauri. Мост к фейку (до склейки с S1)
// убран на этапе F: IPC S1 в бэкенде есть, фейк живёт только в `--mode fake`.
import { invoke } from "@tauri-apps/api/core";
import { listen } from "@tauri-apps/api/event";
import type { Adapter, Cmd } from "./api";

// ponytail: у бэкенда пока нет этих команд — блоки на экранах скрыты (§ 5.4).
// Убрать имя отсюда, когда владелец добавит команду.
const MISSING = new Set<Cmd>(["title_details", "state_by_uid", "titles_without_dir", "state_patch_uid", "remove_bookmark_uid"]);

export const tauriAdapter: Adapter = {
  call: (cmd, args) => invoke(cmd, (args ?? {}) as Record<string, unknown>),
  on(event, fn) {
    const off = listen(event, (e) => fn(e.payload as never));
    return () => void off.then((f) => f());
  },
  has: (cmd) => !MISSING.has(cmd),
};
