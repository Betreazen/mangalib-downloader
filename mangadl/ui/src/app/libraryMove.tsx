// Перенос библиотеки при смене папки вывода (Настройки → «Скачивание»).
// Очередь загрузок на время переноса — на паузе (после — как было); ход —
// событие library://move: полоса в Настройках и тост, видимый с любого экрана.
import { createStore } from "zustand/vanilla";
import { useStore } from "zustand";
import { toast } from "sonner";
import { Bar } from "../components/Bar";
import { call, on } from "../ipc/api";
import type { MoveProgress, MoveReport } from "../ipc/types";
import { plural, size } from "../lib/format";
import { device } from "../state/device";
import { downloads, queryClient } from "./runtime";

interface MoveState {
  active: boolean;
  to: string;
  progress: MoveProgress | null;
}

export const moveStore = createStore<MoveState>(() => ({ active: false, to: "", progress: null }));
export const useMove = <T,>(pick: (s: MoveState) => T) => useStore(moveStore, pick);

on("library://move", (p) => {
  if (moveStore.getState().active) moveStore.setState({ progress: p });
});

const TOAST = "library-move";
const TITLES: [string, string, string] = ["тайтл", "тайтла", "тайтлов"];

/** «3.2 ГБ из 10 ГБ · 120 / 4000 файлов». */
export function moveLabel(p: MoveProgress | null): string {
  if (!p) return "Готовлюсь…";
  return `${size(p.done_bytes)} из ${size(p.total_bytes)} · ${p.done_files} / ${p.total_files} файлов`;
}

export function MoveBar() {
  const p = useMove((s) => s.progress);
  return <Bar value={p && p.total_bytes > 0 ? p.done_bytes / p.total_bytes : 0} label="Перенос библиотеки" />;
}

function MoveToast() {
  const p = useMove((s) => s.progress);
  return (
    <span className="flex min-w-0 flex-1 flex-col gap-1.5">
      <b>Переношу библиотеку…</b>
      <MoveBar />
      <span className="num text-[12px] text-dim">{moveLabel(p)}</span>
    </span>
  );
}

/** Дождаться, пока идущее задание очереди остановится (пауза после главы). */
function waitIdle(): Promise<void> {
  return new Promise((resolve) => {
    if (!downloads.store.getState().job) return resolve();
    const off = downloads.store.subscribe((s) => {
      if (!s.job) {
        off();
        resolve();
      }
    });
  });
}

/** Перенести `from/Library` → `to/Library`; путь вывода меняется только после успеха. */
export async function moveLibrary(from: string, to: string): Promise<MoveReport | null> {
  if (moveStore.getState().active) return null;
  const wasPaused = downloads.store.getState().paused;
  moveStore.setState({ active: true, to, progress: null });
  toast(<MoveToast />, { id: TOAST, duration: Infinity });
  downloads.setPaused(true);
  try {
    await waitIdle();
    const r = await call("library_move", { from, to });
    downloads.retarget(from, to);
    device.setState({ outputRoot: to });
    void queryClient.invalidateQueries({ queryKey: ["library"] });
    void queryClient.invalidateQueries({ queryKey: ["disk-free"] });
    const done = `Библиотека перенесена: ${plural(r.titles, TITLES)}, ${size(r.bytes)}`;
    toast(done, { id: TOAST, duration: 6000 });
    void call("notify_show", { note: { title: "Перенос завершён", body: done, route: "/settings/download" } }).catch(() => {});
    if (r.kept.length > 0 || r.cleanup_errors.length > 0) {
      const kept = r.kept.length > 0 ? `Остались на старом месте (файлы другого размера в новой папке): ${r.kept.join(", ")}. ` : "";
      const left = r.cleanup_errors.length > 0 ? `Часть старых файлов не удалилась (заняты?) — их можно удалить вручную.` : "";
      toast.warning(`${kept}${left}`, { duration: 15000 });
    }
    return r;
  } catch (e) {
    toast(`Перенос не удался: ${String(e).replace(/\.?$/, ".")} Библиотека осталась в прежней папке.`, { id: TOAST, duration: 12000 });
    return null;
  } finally {
    moveStore.setState({ active: false, progress: null });
    if (!wasPaused) downloads.setPaused(false);
  }
}
