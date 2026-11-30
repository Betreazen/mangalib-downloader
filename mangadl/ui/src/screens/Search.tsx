// Поиск (UI-SPEC § 5, макеты Search/SearchEmpty): запрос в адресе, строка
// статуса по сайтам, одна строка на тайтл, пустое состояние — недавние
// запросы и «Недавно смотрел».
import { useQuery } from "@tanstack/react-query";
import clsx from "clsx";
import { Search as SearchIcon, X } from "lucide-react";
import { useState, type FormEvent } from "react";
import { Link, useLocation, useSearch } from "wouter";
import { queryClient } from "../app/runtime";
import { Chip } from "../components/Chip";
import { Cover } from "../components/Cover";
import { call, has } from "../ipc/api";
import { useBootstrap, useHistory, useLibrary, useLibraryDetails, useRecent, useSettings, useHere } from "../ipc/queries";
import { Recent } from "./Main";
import type { AggregatedTitle } from "../ipc/types";
import { searchSources, visible } from "../lib/adult";
import { bestPerSource } from "../lib/chapters";
import { ago, plural } from "../lib/format";
import { normTitle } from "./title/model";

const isCoarse = () => matchMedia("(pointer: coarse)").matches;

export function Search() {
  const q = new URLSearchParams(useSearch()).get("q") ?? "";
  // key: новый запрос из адреса (недавний, палитра, Топ) — свежее поле ввода.
  return <SearchView key={q} q={q} />;
}

function SearchView({ q }: { q: string }) {
  const [, navigate] = useLocation();
  const [text, setText] = useState(q);
  const boot = useBootstrap();
  const adult = useSettings().data?.adult ?? false;
  const ids = boot.data ? searchSources(boot.data.sources, adult) : null;

  const res = useQuery({
    queryKey: ["search", q, ids],
    queryFn: async () => {
      const t0 = performance.now();
      const r = await call("search_all", { query: q, sourceIds: ids });
      void call("history_push", { kind: "search", key: normTitle(q), value: { q } }).then(() => queryClient.invalidateQueries({ queryKey: ["history", "search"] }));
      return { ...r, ms: performance.now() - t0 };
    },
    enabled: !!q.trim() && !!boot.data,
    staleTime: 5 * 60_000,
  });

  const submit = (e: FormEvent) => {
    e.preventDefault();
    const v = text.trim();
    if (v && v !== q) navigate(`/search?q=${encodeURIComponent(v)}`);
  };

  const asked = ids ? ids.length : (boot.data?.sources.length ?? 0);
  const titles = visible(
    (res.data?.titles ?? []).map((t) => ({ ...t, adult: t.matches.some((m) => m.result.adult) })),
    adult,
  );
  const failed = res.data?.errors ?? [];

  return (
    <div className="flex flex-col gap-5 px-9 pt-7 pb-9 mob:px-4 mob:pt-4">
      <form onSubmit={submit} role="search" className="flex items-center gap-3 border-2 border-rule bg-bg-deep px-4 shadow-[6px_6px_0_var(--accent)]">
        <SearchIcon size={22} aria-hidden="true" className="text-dim" />
        <input
          value={text}
          onChange={(e) => setText(e.target.value)}
          autoFocus={!isCoarse()}
          placeholder="Название на любом языке…"
          aria-label="Найти мангу"
          className="font-display min-w-0 flex-1 bg-transparent py-3.5 text-[22px] mob:text-[18px] text-fg outline-none placeholder:text-dim"
        />
        <span className="num text-[12px] text-dim">{text.trim() ? <kbd className="border-[1.5px] border-rule-soft px-2 py-0.5">Enter</kbd> : plural(asked, ["сайт", "сайта", "сайтов"])}</span>
      </form>

      {!q.trim() ? (
        <Empty />
      ) : res.isPending ? (
        <p className="text-dim">Опрашиваю источники…</p>
      ) : res.isError ? (
        <p role="alert" className="text-crit">{String(res.error)}</p>
      ) : (
        <>
          <Status count={titles.length} asked={asked} failed={failed} ms={res.data.ms} adult={adult} />
          {titles.length === 0 ? (
            <p className="text-dim">Ничего не найдено.</p>
          ) : (
            <ul className="m-0 flex list-none flex-col gap-3 p-0">
              {titles.map((t, i) => (
                <Row key={t.key_title + i} t={t} first={i === 0} q={q} ids={ids} />
              ))}
            </ul>
          )}
          <p className="m-0 text-[12px] text-dim">«лучший» = больше всего уникальных глав по (том, номер), не по числу строк у сайта.</p>
        </>
      )}
    </div>
  );
}

function Status({ count, asked, failed, ms, adult }: { count: number; asked: number; failed: { source_id: string; message: string }[]; ms: number; adult: boolean }) {
  const [open, setOpen] = useState(false);
  const boot = useBootstrap();
  const name = (id: string) => boot.data?.sources.find((s) => s.id === id)?.name ?? id;
  const adultSites = boot.data?.sources.filter((s) => s.adult).map((s) => s.name) ?? [];
  return (
    <div className="flex flex-col gap-2">
      <div className="num flex flex-wrap items-center gap-3 text-[12px] text-fg-2">
        <span>
          {plural(count, ["тайтл", "тайтла", "тайтлов"])} · {asked - failed.length} из {asked} сайтов ответили · {(ms / 1000).toFixed(1).replace(".", ",")} с
        </span>
        {failed.length > 0 && (
          <button type="button" aria-expanded={open} onClick={() => setOpen((v) => !v)} className="cursor-pointer border-[1.5px] border-warn px-2 py-0.5 text-warn">
            {plural(failed.length, ["сайт не ответил", "сайта не ответили", "сайтов не ответили"])} ▾
          </button>
        )}
        {!adult && adultSites.length > 0 && <span className="text-dim">18+ скрыто · {adultSites.join(", ")} не опрашивались</span>}
      </div>
      {open && (
        <ul className="m-0 list-none border-2 border-warn p-3 text-[12px]">
          {failed.map((f) => (
            <li key={f.source_id}>
              <b>{name(f.source_id)}</b>: <span className="text-fg-2">{f.message.slice(0, 120)}</span>
            </li>
          ))}
        </ul>
      )}
    </div>
  );
}

function Row({ t, first, q, ids }: { t: AggregatedTitle; first: boolean; q: string; ids: string[] | null }) {
  const lib = useLibrary();
  const recent = useRecent();
  const boot = useBootstrap();
  const here = useHere();
  const best = bestPerSource(t);
  const top = best[0];
  const alt = [...new Set(t.matches.flatMap((m) => m.result.alt_titles))].filter((a) => a !== t.key_title);
  const mine = lib.data?.find((l) => normTitle(l.title) === normTitle(t.key_title));
  const seen = recent.data?.find((h) => normTitle(h.value.title) === normTitle(t.key_title));
  const name = (id: string) => boot.data?.sources.find((s) => s.id === id)?.name ?? id;
  const where = mine ? `${here.short} ${mine.chapters}` : seen ? `смотрел ${ago(seen.updated_at)}` : "не скачано";
  const href = `/title?norm=${encodeURIComponent(normTitle(t.key_title))}&from=${encodeURIComponent(q)}`;

  // Тайтл уже найден — кладём его в кэш Тайтла, чтобы тот не искал заново.
  const prime = () => queryClient.setQueryData(["title-agg", normTitle(t.key_title), ids], t);

  return (
    <li>
      <Link
        href={href}
        onClick={prime}
        className={clsx(
          "grid grid-cols-[64px_minmax(0,1fr)_auto] items-center gap-4 mob:grid-cols-[56px_minmax(0,1fr)] mob:gap-3 border-2 p-3 text-fg no-underline [@media(hover:hover)]:hover:border-rule",
          first ? "border-rule bg-panel shadow-[6px_6px_0_var(--accent-2)]" : "border-rule-soft",
        )}
      >
        <Cover title={t.key_title} src={top?.result.cover} label={0} className="w-16" />
        <div className="flex min-w-0 flex-col gap-1.5">
          <span className="flex items-center gap-2">
            <b className="font-display truncate text-[20px] font-normal">{t.key_title}</b>
            {mine && <Chip tone="mine">в Моём</Chip>}
            {t.matches.some((m) => m.result.adult) && <Chip tone="adult">18+</Chip>}
          </span>
          {alt.length > 0 && <span className="truncate text-[13px] text-dim">{alt.join(" · ")}</span>}
          <span className="flex flex-wrap gap-1.5">
            {best.map((m, i) => (
              <Chip key={m.result.source_id} tone={i === 0 ? "ok" : "plain"}>
                {name(m.result.source_id)} {m.chapters_count ?? "?"}
              </Chip>
            ))}
          </span>
        </div>
        <span className="flex flex-col items-end gap-1 text-right mob:col-span-2 mob:flex-row mob:flex-wrap mob:items-baseline mob:justify-start mob:gap-x-3 mob:text-left">
          <span className="eyebrow whitespace-nowrap">лучший источник</span>
          <b className={clsx("whitespace-nowrap", top?.chapters_count != null ? "font-display text-[20px] font-normal" : "text-[13px] text-fg-2")}>{top?.chapters_count != null ? `${top.chapters_count} гл.` : "уточню при открытии"}</b>
          <span className={clsx("num text-[11px] whitespace-nowrap mob:ml-auto", mine ? "text-ok" : "text-dim")}>{where}</span>
        </span>
      </Link>
    </li>
  );
}

function Empty() {
  const searches = useHistory<{ q: string }>("search");
  const lib = useLibraryDetails();
  const adult = useSettings().data?.adult ?? false;
  const [, navigate] = useLocation();
  const canRemove = has("history_remove");
  const remove = async (key?: string) => {
    await call("history_remove", { kind: "search", key });
    void queryClient.invalidateQueries({ queryKey: ["history", "search"] });
  };
  return (
    <div className="flex flex-col gap-7">
      {(searches.data?.length ?? 0) > 0 && (
        <section className="flex flex-col gap-2.5">
          <div className="flex items-baseline gap-3">
            <h2 className="font-display m-0 text-[18px] font-normal">Недавние запросы</h2>
            {canRemove && (
              <button type="button" onClick={() => void remove()} className="cursor-pointer text-[13px] text-link">
                Очистить
              </button>
            )}
          </div>
          <ul className="m-0 flex list-none flex-wrap gap-2 p-0">
            {searches.data!.map((h) => (
              <li key={h.key} className="flex items-center border-2 border-rule-soft">
                <button type="button" onClick={() => navigate(`/search?q=${encodeURIComponent(h.value.q)}`)} className="cursor-pointer px-3 py-1.5 text-[14px]">
                  {h.value.q}
                </button>
                {canRemove && (
                  <button type="button" aria-label={`Удалить «${h.value.q}»`} onClick={() => void remove(h.key)} className="cursor-pointer border-l-2 border-rule-soft px-2 py-1.5 text-dim">
                    <X size={14} aria-hidden="true" />
                  </button>
                )}
              </li>
            ))}
          </ul>
          <span className="text-[12px] text-dim">Общие для всех твоих устройств</span>
        </section>
      )}
      <Recent library={lib.items} adult={adult} />
      <p className="m-0 text-[13px] text-dim">
        Совет: <kbd className="num border-[1.5px] border-rule-soft px-1.5">Ctrl K</kbd> открывает поиск с любого экрана.
      </p>
    </div>
  );
}
