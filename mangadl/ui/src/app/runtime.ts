// Синглтоны приложения: кэш запросов, очередь загрузок и подписки на события
// IPC (одна на всё приложение, без отписки — как в v2).
import { QueryClient } from "@tanstack/react-query";
import { call, on } from "../ipc/api";
import { createDownloads } from "../state/downloads";
import type { SyncedSettings } from "../ipc/types";

export const queryClient = new QueryClient({
  defaultOptions: {
    // IPC локальный: ретраи только маскируют ошибку, окно и так в фокусе.
    queries: { retry: false, refetchOnWindowFocus: false, staleTime: 30_000 },
  },
});

const synced = () => queryClient.getQueryData<SyncedSettings>(["settings"]) ?? {};

export const downloads = createDownloads({
  download: (t, opts) =>
    call("download_chapters", {
      sourceId: t.sourceId,
      mangaId: t.mangaId,
      mangaTitle: t.title,
      cover: t.cover,
      chapters: t.chapters,
      outputRoot: t.outputRoot,
      opts,
      adult: t.adult,
    }),
  cancel: () => call("cancel_download"),
  opts: () => ({ make_cbz_files: synced().makeCbz ?? false, skip_existing: synced().skipExisting ?? true }),
});

on("download://progress", (p) => downloads.progress(p));
// Готовая скачка меняет библиотеку: инвалидируем то, что её показывает.
downloads.store.subscribe((s, prev) => {
  if (s.history.length !== prev.history.length) {
    void queryClient.invalidateQueries({ queryKey: ["library"] });
  }
});
on("tracker://done", () => void queryClient.invalidateQueries({ queryKey: ["tracker"] }));
on("sync://done", () => {
  for (const k of ["auth", "history", "settings", "library"]) void queryClient.invalidateQueries({ queryKey: [k] });
});
