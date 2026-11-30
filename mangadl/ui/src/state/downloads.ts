// Очередь загрузок (спека S2 § 6.2) — перенос App.svelte:106–141 v2.
// В памяти (D18), FIFO, строго одна задача за раз (в Rust то же стережёт
// DOWNLOAD_BUSY). Новое: перестановка ожидающих и «пауза после текущей».
import { createStore } from "zustand/vanilla";
import { useStore } from "zustand";
import type { ChapterInfo, DownloadProgress, DownloadReport, JobOpts } from "../ipc/types";

export interface Task {
  id: number;
  /** Снимок папки в момент постановки (как в v2). */
  outputRoot: string;
  title: string;
  sourceId: string;
  mangaId: string;
  cover: string | null;
  chapters: ChapterInfo[];
  adult: boolean | null;
  /** Откуда задание: «трекер», «с телефона» (D19) — подпись в панели. */
  origin?: string;
  /** id удалённой команды S4: итог уходит отправителю (remote_command_report). */
  remoteId?: string;
  /** «Перекачать с этого источника» (D65 п.7): главы заменяются, skip-existing выкл. */
  overwrite?: boolean;
}

export interface Job extends Task {
  status: "running" | "done" | "error";
  progress: DownloadProgress | null;
  report: DownloadReport | null;
  error: string | null;
}

export interface DownloadsState {
  queue: Task[];
  job: Job | null;
  history: Job[];
  paused: boolean;
}

/** Что очередь зовёт снаружи: IPC и настройки на момент старта. */
export interface Runner {
  download(task: Task, opts: JobOpts): Promise<DownloadReport>;
  cancel(): Promise<unknown>;
  /** Остановить идущее задание после текущей главы (D44/Q-S2-7). */
  pause(): Promise<unknown>;
  opts(): JobOpts;
}

export function createDownloads(runner: Runner) {
  let seq = 0;
  const store = createStore<DownloadsState>(() => ({ queue: [], job: null, history: [], paused: false }));
  const { getState: get, setState: set } = store;

  async function pump() {
    const { job, queue, paused } = get();
    if (job || paused || queue.length === 0) return;
    const [next, ...rest] = queue as [Task, ...Task[]];
    set({ queue: rest, job: { ...next, status: "running", progress: null, report: null, error: null } });
    let done: Job;
    try {
      // makeCbz/skipExisting читаются в момент старта, а не постановки (как в v2).
      const opts = runner.opts();
      const report = await runner.download(next, next.overwrite ? { ...opts, skip_existing: false } : opts);
      done = { ...get().job!, status: "done", report };
    } catch (e) {
      done = { ...get().job!, status: "error", error: String(e) };
    }
    // Пауза после главы: недокачанный хвост задания — обратно в начало очереди.
    const left = done.report?.paused ? done.report.chapters_remaining : 0;
    const tail = left > 0 ? [{ ...next, id: ++seq, chapters: next.chapters.slice(-left) }] : [];
    set((s) => ({ job: null, queue: [...tail, ...s.queue], history: [done, ...s.history] }));
    void pump();
  }

  const actions = {
    enqueue(tasks: Omit<Task, "id">[]) {
      set((s) => ({ queue: [...s.queue, ...tasks.map((t) => ({ ...t, id: ++seq }))] }));
      void pump();
    },
    /** Прогресс только для идущей задачи: поздние события старой не перетирают новую. */
    progress(p: DownloadProgress) {
      const job = get().job;
      if (job?.status === "running") set({ job: { ...job, progress: p } });
    },
    remove(id: number) {
      set((s) => ({ queue: s.queue.filter((t) => t.id !== id) }));
    },
    reorder(queue: Task[]) {
      set({ queue });
    },
    cancelCurrent() {
      return runner.cancel();
    },
    /** Библиотека переехала: ожидающие задания пишут уже в новую папку. */
    retarget(from: string, to: string) {
      set((s) => ({ queue: s.queue.map((t) => (t.outputRoot === from ? { ...t, outputRoot: to } : t)) }));
    },
    setPaused(paused: boolean) {
      set({ paused });
      // Идущее задание (несколько глав одним вызовом) — стоп после текущей главы.
      if (paused && get().job) void runner.pause();
      if (!paused) void pump();
    },
  };
  return { store, ...actions };
}

export type Downloads = ReturnType<typeof createDownloads>;

export function useDownloadsState<T>(d: Downloads, pick: (s: DownloadsState) => T): T {
  return useStore(d.store, pick);
}
