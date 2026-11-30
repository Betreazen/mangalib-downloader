// Топ-100 (UI-SPEC § 5, макет Top): тройка лидеров карточками + плотный
// список. Кэш старше суток (или нет кэша) — фоновое обновление, как в v2.
import { useQuery } from "@tanstack/react-query";
import clsx from "clsx";
import { useEffect, useState } from "react";
import { toast } from "sonner";
import { Link } from "wouter";
import { queryClient } from "../app/runtime";
import { Button } from "../components/Button";
import { Chip } from "../components/Chip";
import { Cover } from "../components/Cover";
import { call } from "../ipc/api";
import { useLibrary, useSettings } from "../ipc/queries";
import type { TopCache, TopEntry } from "../ipc/types";
import { visible } from "../lib/adult";
import { ago, votes } from "../lib/format";
import { normTitle } from "./title/model";

const DAY_S = 24 * 3600;
const ABBR: Record<string, string> = { mangalib: "ML", remanga: "RM", senkuro: "SK" };
const score = (n: number) => n.toFixed(2).replace(".", ",");
const one = (n: number) => n.toFixed(1).replace(".", ",");
const find = (e: TopEntry) => `/search?q=${encodeURIComponent(e.title)}`;

export function Top() {
  const cache = useQuery({ queryKey: ["top"], queryFn: () => call("top_get"), staleTime: Infinity });
  const [busy, setBusy] = useState(false);
  const lib = useLibrary();
  const adult = useSettings().data?.adult ?? false;
  const mine = new Set((lib.data ?? []).map((t) => normTitle(t.title)));

  const refresh = async () => {
    if (busy) return;
    setBusy(true);
    try {
      queryClient.setQueryData<TopCache>(["top"], await call("top_refresh"));
    } catch (e) {
      toast.error(String(e)); // все сайты упали
    } finally {
      setBusy(false);
    }
  };
  // Нет кэша или он старше суток — собрать в фоне (v2: Top100.svelte:30).
  const c = cache.data;
  const stale = cache.isSuccess && (!c || Date.now() / 1000 - c.updated_at > DAY_S);
  useEffect(() => {
    if (stale) void refresh();
    // eslint-disable-next-line react-hooks/exhaustive-deps -- один раз на устаревший кэш
  }, [stale]);

  const entries = visible(c?.entries ?? [], adult);
  const [first, second, third] = entries;

  return (
    <div className="flex flex-col gap-6 px-9 pt-7 pb-9 mob:px-4 mob:pt-4">
      <header className="flex flex-wrap items-end gap-4">
        <div className="mr-auto flex flex-col gap-1">
          <h1 className="font-display m-0 text-[40px] leading-none font-normal mob:text-[32px]">Топ-100</h1>
          <span className="text-[13px] text-dim">MangaLib + ReManga + Senkuro · байесовский балл, оценки приведены к 10</span>
        </div>
        <span className="num text-[12px] text-dim">{busy ? "собираю…" : c ? `обновлено ${ago(c.updated_at * 1000)}` : "кэша ещё нет"}</span>
        <Button disabled={busy} onClick={() => void refresh()} className="mob:px-3 mob:py-2 mob:text-[13px]">
          {busy ? "Собираю…" : "Обновить"}
        </Button>
      </header>

      {c && c.errors.length > 0 && <p className="m-0 text-[13px] text-warn">Часть сайтов не ответила: {c.errors.join("; ")}</p>}
      {!c && (busy ? <p className="text-dim">Собираю каталоги… это около минуты.</p> : <p className="text-dim">Кэша ещё нет — нажмите «Обновить».</p>)}

      {first && (
        <section className="rise grid grid-cols-3 gap-5 mob:grid-cols-1 mob:gap-3" aria-label="Тройка лидеров">
          {[first, second, third].map((e, i) => e && <Leader key={e.norm_title} e={e} place={i + 1} mine={mine.has(e.norm_title)} />)}
        </section>
      )}

      {entries.length > 3 && (
        <section className="rise flex flex-col" style={{ ["--i" as string]: 1 }}>
          <div className="eyebrow grid grid-cols-[48px_28px_minmax(0,1fr)_160px_minmax(0,1.2fr)] gap-4 mob:hidden border-b-2 border-rule pb-2">
            <span>#</span>
            <span />
            <span>тайтл</span>
            <span>балл</span>
            <span>по сайтам · голоса</span>
          </div>
          <ol className="m-0 list-none p-0">
            {entries.slice(3, 100).map((e, i) => (
              <li key={e.norm_title}>
                <Link
                  href={find(e)}
                  className="grid grid-cols-[48px_28px_minmax(0,1fr)_160px_minmax(0,1.2fr)] items-center gap-4 mob:grid-cols-[32px_28px_minmax(0,1fr)_56px] mob:gap-2.5 border-b border-rule-soft py-2 text-fg no-underline [@media(hover:hover)]:hover:bg-hover"
                >
                  <span className="font-display text-[18px] text-dim">{i + 4}</span>
                  <Cover title={e.title} src={e.cover} label={0} thin className="w-7" />
                  <span className="flex min-w-0 items-center gap-2">
                    <b className="truncate font-semibold">{e.title}</b>
                    {mine.has(e.norm_title) && <Chip tone="mine">в Моём</Chip>}
                  </span>
                  <span className="flex flex-col gap-1">
                    <b className="num text-[15px]">{score(e.score)}</b>
                    <span className="h-1 bg-hover">
                      <i className="block h-full bg-accent" style={{ width: `${(e.score / 10) * 100}%` }} />
                    </span>
                  </span>
                  <span className="flex flex-wrap gap-1.5 mob:col-start-3 mob:col-end-5">
                    {Object.entries(e.sites).map(([sid, s]) => (
                      <Chip key={sid}>
                        {ABBR[sid] ?? sid} {one(s.rating10)}
                        {s.votes > 0 && ` · ${votes(s.votes)}`}
                      </Chip>
                    ))}
                  </span>
                </Link>
              </li>
            ))}
          </ol>
        </section>
      )}
    </div>
  );
}

function Leader({ e, place, mine }: { e: TopEntry; place: number; mine: boolean }) {
  return (
    <Link
      href={find(e)}
      className={clsx(
        "relative mt-4 flex gap-4 border-2 border-rule bg-panel p-4 pt-5 text-fg no-underline mob:mt-3 mob:gap-3 mob:p-3 mob:pt-4",
        // Один акцент на экран: розовая тень только у первого места.
        place === 1 ? "shadow-[6px_6px_0_var(--accent-2)]" : "[@media(hover:hover)]:hover:shadow-[4px_4px_0_var(--accent)]",
      )}
    >
      {/* Место — на углу кадра, как номер страницы манги. */}
      <span className="font-display absolute -top-7 left-2 text-[52px] leading-none text-accent-2-fg mob:-top-5 mob:text-[36px]">{place}</span>
      <Cover title={e.title} src={e.cover} label={0} className="w-20 self-start mob:w-14" />
      <div className="flex min-w-0 flex-col gap-1.5">
        <b className="font-display text-[18px] leading-tight font-normal mob:text-[16px]">{e.title}</b>
        <span className="flex flex-col gap-1">
          <b className="font-display text-[30px] leading-none font-normal mob:text-[24px]">{score(e.score)}</b>
          <span className="h-1.5 w-full bg-hover">
            <i className="block h-full bg-accent" style={{ width: `${(e.score / 10) * 100}%` }} />
          </span>
        </span>
        <span className="num text-[11px] text-dim">
          {Object.entries(e.sites)
            .map(([sid, s]) => `${ABBR[sid] ?? sid} ${one(s.rating10)}`)
            .join(" · ")}
        </span>
        {mine && <Chip tone="mine" className="self-start">в Моём</Chip>}
      </div>
    </Link>
  );
}
