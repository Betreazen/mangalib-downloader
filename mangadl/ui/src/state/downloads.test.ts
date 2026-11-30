import { describe, expect, it } from "vitest";
import { createDownloads, type Runner, type Task } from "./downloads";
import type { DownloadReport } from "../ipc/types";

const report = (t: string): DownloadReport => ({
  manga_title: t, chapters_done: 1, chapters_failed: 0, chapters_locked: 0,
  chapters_unreleased: 0, chapters_skipped: 0, errors: [], output_dir: t, cancelled: false, paused: false, chapters_remaining: 0,
});
const task = (title: string): Omit<Task, "id"> => ({
  outputRoot: "R", title, sourceId: "s", mangaId: title, cover: null, chapters: [], adult: null,
});

/** Раннер, у которого каждую скачку завершаем вручную. */
function manualRunner() {
  const pending: { title: string; resolve: (r: DownloadReport) => void; reject: (e: unknown) => void }[] = [];
  let cbz = false;
  const seenOpts: boolean[] = [];
  const runner: Runner = {
    download: (t, opts) => {
      seenOpts.push(opts.make_cbz_files);
      return new Promise((resolve, reject) => pending.push({ title: t.title, resolve, reject }));
    },
    cancel: async () => null,
    pause: async () => void pauses++,
    opts: () => ({ make_cbz_files: cbz, skip_existing: true }),
  };
  let pauses = 0;
  return { runner, pending, seenOpts, setCbz: (v: boolean) => (cbz = v), pauses: () => pauses };
}
const ch = (n: number) => ({ chapter_id: String(n), volume: "", number: String(n), name: "", team: "", branch_id: null });
const tick = () => new Promise((r) => setTimeout(r, 0));

describe("очередь загрузок", () => {
  it("FIFO и строго одна задача за раз", async () => {
    const m = manualRunner();
    const d = createDownloads(m.runner);
    d.enqueue([task("A"), task("B")]);
    expect(m.pending.map((p) => p.title)).toEqual(["A"]);
    expect(d.store.getState().queue.map((t) => t.title)).toEqual(["B"]);
    m.pending[0]!.resolve(report("A"));
    await tick();
    expect(m.pending.map((p) => p.title)).toEqual(["A", "B"]);
    expect(d.store.getState().history[0]!.status).toBe("done");
  });

  it("retarget: ожидающие задания старой папки — в новую", () => {
    const m = manualRunner();
    const d = createDownloads(m.runner);
    d.setPaused(true);
    d.enqueue([task("A"), { ...task("B"), outputRoot: "Other" }]);
    d.retarget("R", "E:/Manga");
    expect(d.store.getState().queue.map((t) => t.outputRoot)).toEqual(["E:/Manga", "Other"]);
  });

  it("прогресс применяется только к идущей задаче", async () => {
    const m = manualRunner();
    const d = createDownloads(m.runner);
    const p = { message: "", chapters_done: 0, chapters_total: 1, pages_done: 3, pages_total: 9 };
    d.progress(p); // задачи нет — игнор
    expect(d.store.getState().job).toBeNull();
    d.enqueue([task("A")]);
    d.progress(p);
    expect(d.store.getState().job!.progress).toEqual(p);
  });

  it("ошибка задачи не останавливает очередь", async () => {
    const m = manualRunner();
    const d = createDownloads(m.runner);
    d.enqueue([task("A"), task("B")]);
    m.pending[0]!.reject("Этот тайтл сейчас докачивает трекер — повторите позже.");
    await tick();
    expect(d.store.getState().history[0]).toMatchObject({ status: "error", error: expect.stringContaining("повторите позже") });
    expect(d.store.getState().job!.title).toBe("B");
  });

  it("настройки читаются в момент старта, а не постановки", async () => {
    const m = manualRunner();
    const d = createDownloads(m.runner);
    d.enqueue([task("A"), task("B")]);
    m.setCbz(true);
    m.pending[0]!.resolve(report("A"));
    await tick();
    expect(m.seenOpts).toEqual([false, true]);
  });

  it("перекачка (overwrite) выключает skip-existing только своей задаче", async () => {
    const seen: boolean[] = [];
    const d = createDownloads({
      download: async (t, opts) => (seen.push(opts.skip_existing), report(t.title)),
      cancel: async () => null,
      pause: async () => null,
      opts: () => ({ make_cbz_files: false, skip_existing: true }),
    });
    d.enqueue([{ ...task("A"), overwrite: true }, task("B")]);
    await tick();
    await tick();
    expect(seen).toEqual([false, true]);
  });

  it("пауза не прерывает текущую, но держит следующую", async () => {
    const m = manualRunner();
    const d = createDownloads(m.runner);
    d.enqueue([task("A"), task("B")]);
    d.setPaused(true);
    m.pending[0]!.resolve(report("A"));
    await tick();
    expect(d.store.getState().job).toBeNull();
    expect(m.pending).toHaveLength(1);
    d.setPaused(false);
    expect(d.store.getState().job!.title).toBe("B");
  });

  it("пауза посреди задания: стоп после главы, остаток — в начало очереди, «Продолжить» с него", async () => {
    const m = manualRunner();
    const d = createDownloads(m.runner);
    d.enqueue([{ ...task("A"), chapters: [1, 2, 3].map(ch) }, task("B")]);
    d.setPaused(true);
    expect(m.pauses()).toBe(1); // ядро просят остановиться после текущей главы
    m.pending[0]!.resolve({ ...report("A"), paused: true, chapters_remaining: 2 });
    await tick();
    const s = d.store.getState();
    expect(s.job).toBeNull();
    expect(s.queue.map((t) => [t.title, t.chapters.map((c) => c.number)])).toEqual([["A", ["2", "3"]], ["B", []]]);
    expect(s.history[0]!.report!.paused).toBe(true);
    d.setPaused(false);
    expect(m.pending.map((p) => p.title)).toEqual(["A", "A"]);
    expect(d.store.getState().queue.map((t) => t.title)).toEqual(["B"]);
  });

  it("пауза без идущего задания ядро не зовёт; отмена остаток не возвращает", async () => {
    const m = manualRunner();
    const d = createDownloads(m.runner);
    d.setPaused(true);
    expect(m.pauses()).toBe(0);
    d.setPaused(false);
    d.enqueue([{ ...task("A"), chapters: [1, 2].map(ch) }]);
    m.pending[0]!.resolve({ ...report("A"), cancelled: true, chapters_remaining: 1 });
    await tick();
    expect(d.store.getState().queue).toEqual([]);
  });

  it("перестановка и удаление трогают только ожидающие", () => {
    const m = manualRunner();
    const d = createDownloads(m.runner);
    d.enqueue([task("A"), task("B"), task("C")]);
    const [b, c] = d.store.getState().queue;
    d.reorder([c!, b!]);
    d.remove(b!.id);
    expect(d.store.getState().queue.map((t) => t.title)).toEqual(["C"]);
    expect(d.store.getState().job!.title).toBe("A");
  });
});
