// Синглтоны приложения: кэш запросов, очередь загрузок и подписки на события
// IPC (одна на всё приложение, без отписки — как в v2).
import { QueryClient, type Query } from "@tanstack/react-query";
import { call, on } from "../ipc/api";
import { muteSignedOutToasts } from "../lib/signedOut";
import { createDownloads } from "../state/downloads";
import type { AuthStatus, SyncedSettings } from "../ipc/types";

export const queryClient = new QueryClient({
  defaultOptions: {
    // IPC локальный: ретраи только маскируют ошибку, окно и так в фокусе.
    queries: { retry: false, refetchOnWindowFocus: false, staleTime: 30_000 },
  },
});

// Запрос, опоздавший к выходу, есть на любом экране — его not_signed_in не всплывает.
muteSignedOutToasts();

// Вышли из аккаунта (signed_in true → false): фоновые запросы прошлого
// аккаунта отменяем, его кэш сбрасываем — гейт входа и экраны начинают с нуля.
let signedIn: boolean | undefined;
queryClient.getQueryCache().subscribe((e) => {
  if (e.type !== "updated" || e.query.queryKey[0] !== "auth") return;
  const now = (e.query.state.data as AuthStatus | undefined)?.signed_in;
  if (signedIn && now === false) {
    const others = { predicate: (q: Query) => q.queryKey[0] !== "auth" && q.queryKey[0] !== "bootstrap" };
    void queryClient.cancelQueries(others).then(() => queryClient.removeQueries(others));
  }
  if (now !== undefined) signedIn = now;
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
  pause: () => call("pause_download"),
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
  for (const k of ["auth", "history", "settings"]) void queryClient.invalidateQueries({ queryKey: [k] });
  // Синк меняет состояние тайтлов (library_title, тайтлы без папки), а не папки
  // на диске. library_list не трогаем: он публикует инвентарь, публикация пинает
  // синк — по sync://done выходил опрос раз в секунду (S4).
  void queryClient.invalidateQueries({ queryKey: ["library"], predicate: (q) => q.queryKey.length > 2 });
});
