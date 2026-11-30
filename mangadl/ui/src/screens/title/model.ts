// Данные экрана Тайтла (спека S2 § 4): локальное из библиотеки + источники
// с сайтов. Ключи запросов включают все входы — поздний ответ старого
// источника не подменит главы нового (§ 6.1).
import { useQuery } from "@tanstack/react-query";
import { useEffect } from "react";
import { call, has } from "../../ipc/api";
import { useBootstrap, useLibrary, useSettings, useTitleDetail } from "../../ipc/queries";
import type { AggregatedTitle, MangaMeta } from "../../ipc/types";
import { searchSources } from "../../lib/adult";
import { bestPerSource, keyOf } from "../../lib/chapters";

export const normTitle = (s: string) => s.trim().toLowerCase();

/** Найденный тайтл: по паре (сайт, id) из manga.json, иначе по названию. */
function pick(titles: AggregatedTitle[], name: string, meta: MangaMeta | null | undefined): AggregatedTitle | undefined {
  const pairs = Object.entries(meta?.sources ?? {});
  return (
    titles.find((t) => t.matches.some((m) => pairs.some(([s, id]) => m.result.source_id === s && m.result.manga_id === id))) ??
    titles.find((t) => normTitle(t.key_title) === normTitle(name))
  );
}

export function useTitleModel(dirParam: string | null, normParam: string | null) {
  const lib = useLibrary();
  const boot = useBootstrap();
  const adult = useSettings().data?.adult ?? false;
  const dir = dirParam ?? lib.data?.find((t) => normTitle(t.title) === normParam)?.dir ?? null;
  const local = useTitleDetail(dir);
  const name = local.data?.meta?.title ?? lib.data?.find((t) => t.dir === dir)?.title ?? normParam ?? "";
  const ids = boot.data ? searchSources(boot.data.sources, adult) : null;

  // Поиск кладёт сюда найденный тайтл перед переходом (этап D); иначе ищем сами.
  const agg = useQuery({
    queryKey: ["title-agg", normTitle(name), ids],
    queryFn: async () => {
      const r = await call("search_all", { query: name, sourceIds: ids });
      return pick(r.titles, name, local.data?.meta) ?? null;
    },
    enabled: !!name && !!boot.data && (!dir || !local.isPending),
    staleTime: Infinity,
  });
  const enriched = useQuery({
    queryKey: ["enrich", agg.data?.matches.map((m) => `${m.result.source_id}:${m.result.manga_id}`)],
    queryFn: () => call("enrich_title", { title: agg.data! }),
    enabled: !!agg.data,
    staleTime: Infinity,
  });
  const title = enriched.data?.title ?? agg.data ?? null;
  const sources = title ? bestPerSource(title) : [];
  const best = sources[0];
  const details = useQuery({
    queryKey: ["details", best?.result.source_id, best?.result.manga_id],
    queryFn: () => call("title_details", { sourceId: best!.result.source_id, mangaId: best!.result.manga_id }),
    enabled: !!best && has("title_details"),
    retry: false,
  });

  // «Недавно смотрел» (D18): пишет сам фронт при открытии тайтла.
  useEffect(() => {
    if (!best) return;
    const r = best.result;
    void call("history_push", {
      kind: "recent",
      key: `${r.source_id}:${r.manga_id}`,
      value: { title: name, cover_url: r.cover, source_id: r.source_id, manga_id: r.manga_id, chapters: best.chapters_count ?? undefined, adult: r.adult },
    }).catch(() => {});
  }, [best, name]);

  const localKeys = new Set((local.data?.chapters ?? []).map((c) => c.key));
  return {
    dir,
    /** uid тайтла (S1) — есть только у тайтлов библиотеки; нужен командам S4. */
    uid: local.data?.meta?.uid || undefined,
    // Из поиска (norm) приходит нормализованное имя — показываем найденное.
    name: local.data?.meta?.title ?? agg.data?.key_title ?? name,
    local: local.data,
    localKeys,
    agg,
    title,
    sources,
    best,
    errors: enriched.data?.errors ?? [],
    details: details.data,
    adultTitle: title?.matches.some((m) => m.result.adult) ?? local.data?.meta?.adult ?? false,
    cover: best?.result.cover || local.data?.meta?.cover_url || "",
  };
}

export type TitleModel = ReturnType<typeof useTitleModel>;

/** Главы выбранного источника: ключ = (сайт, id) — защита от устаревшего ответа. */
export function useChapters(sourceId: string | undefined, mangaId: string | undefined) {
  return useQuery({
    queryKey: ["chapters", sourceId, mangaId],
    queryFn: () => call("get_chapters", { sourceId: sourceId!, mangaId: mangaId! }),
    enabled: !!sourceId && !!mangaId,
    staleTime: 5 * 60_000,
  });
}

export { keyOf };
