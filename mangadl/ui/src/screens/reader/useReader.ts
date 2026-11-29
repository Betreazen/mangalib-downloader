// Логика читалки (перенос Reader.svelte v2, спека § 6.3): глава и страница,
// переходы между главами, прогресс с дебаунсом 1 с и финальной записью,
// отметки «прочитано», закладки, префы. Asset-scope: library_title всегда
// раньше reader_pages (он же даёт список глав).
import { useQuery } from "@tanstack/react-query";
import { useCallback, useEffect, useRef, useState } from "react";
import { queryClient } from "../../app/runtime";
import { call } from "../../ipc/api";
import { useOutputRoot, useTitleDetail } from "../../ipc/queries";
import type { LibraryTitleDetail, ReaderPrefs, TitleState } from "../../ipc/types";
import { fileSrc } from "../../lib/fileSrc";

export type Zoom = "height" | "width" | "1:1";
const sec = () => Math.floor(Date.now() / 1000);

export function useReader(dir: string, startChapter: string | null, startPage: number) {
  const root = useOutputRoot();
  const detail = useTitleDetail(dir);
  const chapters = detail.data?.chapters ?? [];
  const [chapterDir, setChapterDir] = useState<string | null>(startChapter);
  const [page, setPage] = useState(startPage);
  // Листание назад через начало главы: предыдущая открывается с последней страницы.
  const lastPage = useRef(false);
  const idx = Math.max(0, chapters.findIndex((c) => c.dir === chapterDir));
  const chapter = chapters[idx];

  const pages = useQuery({
    queryKey: ["pages", root, dir, chapter?.dir],
    queryFn: async () => {
      const r = await call("reader_pages", { outputRoot: root, dir, chapterDir: chapter!.dir });
      return { ...r, pages: r.pages.map((p) => fileSrc(p)) };
    },
    enabled: !!root && !!chapter,
    staleTime: Infinity,
  });
  const list = pages.data?.pages ?? [];

  // Новая глава загрузилась: страница с конца при листании назад, клэмп выхода за край.
  useEffect(() => {
    if (!pages.data) return;
    if (lastPage.current) {
      lastPage.current = false;
      setPage(pages.data.pages.length - 1);
    } else setPage((p) => (p >= pages.data.pages.length ? 0 : p));
  }, [pages.data]);

  const state = detail.data?.state;
  const patch = useCallback(
    async (p: Partial<TitleState>) => {
      const next = await call("state_patch", { outputRoot: root, dir, patch: p });
      queryClient.setQueryData<LibraryTitleDetail>(["library", root, "title", dir], (d) => (d ? { ...d, state: next } : d));
      return next;
    },
    [root, dir],
  );

  // Прогресс: дебаунс 1 с; при уходе из читалки — сразу (как в v2).
  const pending = useRef<{ chapter: string; page: number } | null>(null);
  useEffect(() => {
    if (!chapter || !pages.data) return;
    pending.current = { chapter: chapter.key, page };
    const t = setTimeout(() => {
      if (pending.current) void patch({ progress: { ...pending.current, updated_at: sec() } });
      pending.current = null;
    }, 1000);
    return () => clearTimeout(t);
  }, [chapter, page, pages.data, patch]);
  useEffect(
    () => () => {
      if (pending.current) void patch({ progress: { ...pending.current, updated_at: sec() } });
    },
    [patch],
  );

  const markRead = useCallback(() => {
    if (chapter && !state?.read[chapter.key]) void patch({ read: { [chapter.key]: { updated_at: sec() } } });
  }, [chapter, state, patch]);

  const goChapter = (i: number, fromEnd = false) => {
    const c = chapters[i];
    if (!c) return false;
    lastPage.current = fromEnd;
    setChapterDir(c.dir);
    setPage(0);
    return true;
  };

  const prefs: ReaderPrefs & { zoom?: Zoom } = { rtl: false, mirror: false, mode: "", updated_at: 0, ...state?.reader };
  const setPrefs = (p: Partial<ReaderPrefs & { zoom: Zoom }>) =>
    void patch({ reader: { rtl: prefs.rtl, mirror: prefs.mirror, mode: prefs.mode, zoom: prefs.zoom, ...p, updated_at: sec() } as ReaderPrefs });

  const bmKey = chapter ? `${chapter.key}:${page}` : "";
  const bookmarked = !!state?.bookmarks[bmKey];
  const toggleBookmark = async () => {
    if (!chapter) return;
    if (bookmarked) {
      const next = await call("remove_bookmark", { outputRoot: root, dir, key: bmKey });
      queryClient.setQueryData<LibraryTitleDetail>(["library", root, "title", dir], (d) => (d ? { ...d, state: next } : d));
    } else await patch({ bookmarks: { [bmKey]: { chapter: chapter.key, page, note: "", updated_at: sec() } } });
  };

  // Предзагрузка ±2 страниц (страничный режим).
  useEffect(() => {
    for (const d of [-2, -1, 1, 2]) {
      const src = list[page + d];
      if (src) new Image().src = src;
    }
  }, [list, page]);

  return {
    title: detail.data?.meta?.title ?? dir,
    detail,
    chapters,
    idx,
    chapter,
    pages,
    list,
    page,
    setPage,
    goChapter,
    markRead,
    state,
    prefs,
    setPrefs,
    /** Режим: сохранённый, иначе по детекту вебтуна. */
    scroll: prefs.mode ? prefs.mode === "scroll" : !!pages.data?.webtoon,
    bookmarked,
    toggleBookmark,
  };
}

export type ReaderModel = ReturnType<typeof useReader>;
