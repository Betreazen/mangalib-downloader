// «Точнее» (макет TitleMore): источник → перевод → главы галочками; липкий низ.
import { useVirtualizer } from "@tanstack/react-virtual";
import clsx from "clsx";
import { useMemo, useRef, useState } from "react";
import { Button } from "../../components/Button";
import { Chip } from "../../components/Chip";
import { Cover } from "../../components/Cover";
import { useDevices, useHere, useInventoryTitle } from "../../ipc/queries";
import type { ChapterInfo, SourceMatch } from "../../ipc/types";
import { branches, byVolume, inRange, keyOf, missing, parseRange, visibleChapters } from "../../lib/chapters";
import { sourceName, useEnqueue } from "./Title";
import { canonKey, onDevice } from "../../lib/remote";
import { DevicePicker, HERE, keysOf, useSend } from "./remote";
import { useChapters, type TitleModel } from "./model";

const AUTH = /авториз|вход|токен|login/i;

export function More({ m }: { m: TitleModel }) {
  const [sourceId, setSourceId] = useState<string>();
  const src = m.sources.find((s) => s.result.source_id === sourceId) ?? m.best;
  const chapters = useChapters(src?.result.source_id, src?.result.manga_id);
  const [branch, setBranch] = useState("auto");
  const [filter, setFilter] = useState("");
  // Выбор — по chapter_id внутри (источник, ветка): смена любого сбрасывает его.
  const [picked, setPicked] = useState<{ key: string; ids: Set<string> } | null>(null);
  const scope = `${src?.result.source_id}:${branch}`;
  const enqueue = useEnqueue(m);
  const send = useSend(m);
  const [target, setTarget] = useState(HERE);
  const here = useHere();

  const list = useMemo(() => visibleChapters(chapters.data ?? [], branch), [chapters.data, branch]);
  const shown = list.filter((c) => inRange(c, parseRange(filter)));
  const ids = picked?.key === scope ? picked.ids : new Set(missing(list, m.localKeys).filter((c) => !c.paid).map((c) => c.chapter_id));
  const set = (next: Set<string>) => setPicked({ key: scope, ids: next });
  const chosen = list.filter((c) => ids.has(c.chapter_id));
  // Выбранные, что уже лежат на этом ПК (возможно, с другого источника).
  const replace = chosen.filter((c) => m.localKeys.has(keyOf(c)));
  const brs = branches(chapters.data ?? []);
  // «~M МБ» (Q-S2-6): средний размер уже скачанных глав тайтла × выбранные.
  const sized = (m.local?.chapters ?? []).filter((c) => c.bytes > 0);
  const avg = sized.length ? sized.reduce((a, c) => a + c.bytes, 0) / sized.length : 0;
  const mb = Math.round((avg * chosen.length) / 1_048_576);
  const branchLabel = branch === "auto" ? "авто-ветка" : (brs.find((b) => b.id === branch)?.label ?? branch);

  const pickSource = (id: string) => {
    setSourceId(id);
    setBranch("auto");
  };

  return (
    <>
      <div className="rise grid grid-cols-[minmax(0,280px)_minmax(0,240px)_minmax(0,1fr)] gap-6 max-[1180px]:grid-cols-1">
        <section className="flex flex-col gap-2" aria-labelledby="src-h">
          <h2 id="src-h" className="eyebrow m-0 mb-1">
            Источник
          </h2>
          <div role="radiogroup" aria-labelledby="src-h" className="flex flex-col gap-2">
            {m.sources.map((s) => (
              <SourceCard key={s.result.source_id} s={s} best={m.best} on={s === src} error={m.errors.find((e) => e.source_id === s.result.source_id)?.message} onPick={pickSource} />
            ))}
          </div>
          {m.sources.length === 0 && <p className="text-dim">{m.agg.isPending ? "Ищу источники…" : "Источников не нашлось"}</p>}
        </section>

        <section className="flex flex-col gap-2" aria-labelledby="br-h">
          <h2 id="br-h" className="eyebrow m-0 mb-1">
            Перевод{src && ` на ${sourceName(src.result.source_id)}`}
          </h2>
          <div role="radiogroup" aria-labelledby="br-h" className="flex flex-col gap-1.5">
            <Seg on={branch === "auto"} onClick={() => setBranch("auto")} title="Авто" sub="максимум глав из всех веток" />
            {brs.length > 1 && brs.map((b) => <Seg key={b.id} on={branch === b.id} onClick={() => setBranch(b.id)} title={b.label} sub={b.range} mono />)}
          </div>
          <p className="m-0 text-[12px] text-dim">В «Авто» каждая глава берётся из той ветки, где она есть; при пересечении — из первой.</p>
        </section>

        <section className="flex min-w-0 flex-col border-2 border-rule-soft" aria-label="Главы">
          <div className="flex flex-wrap items-center gap-2 border-b-2 border-rule-soft p-2.5">
            <label className="flex items-center gap-2 border-2 border-rule-soft bg-bg-deep px-2.5 py-1.5">
              <span className="num text-[12px] text-dim">гл.</span>
              <input
                value={filter}
                onChange={(e) => setFilter(e.target.value)}
                placeholder="360–374"
                aria-label="Диапазон глав"
                className="num w-24 bg-transparent text-[13px] text-fg outline-none"
              />
            </label>
            <Button size="sm" onClick={() => set(new Set(missing(shown, m.localKeys).filter((c) => !c.paid).map((c) => c.chapter_id)))}>
              Нескачанные
            </Button>
            <Button size="sm" onClick={() => set(new Set(shown.filter((c) => !c.paid).map((c) => c.chapter_id)))}>
              Все
            </Button>
            <Button size="sm" onClick={() => set(new Set())}>
              Снять
            </Button>
          </div>
          {chapters.isPending && src && <p className="p-3 text-dim">Загружаю главы…</p>}
          {chapters.isError && <p className="p-3 text-crit">{String(chapters.error)}</p>}
          <ChapterList m={m} chapters={shown} ids={ids} onToggle={(c) => {
            const next = new Set(ids);
            if (next.has(c.chapter_id)) next.delete(c.chapter_id);
            else next.add(c.chapter_id);
            set(next);
          }} />
        </section>
      </div>

      <footer className="sticky bottom-0 z-10 -mx-9 flex flex-wrap items-center justify-between gap-4 border-t-2 border-rule bg-bg-deep px-9 py-3.5 mob:bottom-[var(--tabs-h)] mob:-mx-4 mob:gap-2 mob:px-4 mob:py-2.5">
        <span className="num text-[13px] text-fg-2 mob:w-full mob:text-[12px]">
          <b className="text-[18px] text-fg mob:text-[16px]">{chosen.length}</b> гл. выбрано{avg > 0 && chosen.length > 0 && ` · ~${mb} МБ`}{src && ` · ${sourceName(src.result.source_id)}, ${branchLabel}`}
        </span>
        <span className="flex items-center gap-2.5 mob:w-full mob:flex-wrap mob:gap-2">
          <DevicePicker m={m} value={target} onChange={setTarget} />
          {/* D65 п.7: те же (том, номер) уже лежат с другого источника — заменить. */}
          {target === HERE && src && replace.length > 0 && (
            <Button
              title={`Заменит ${replace.length} гл. ${here.at} версией с этого источника`}
              className="mob:h-11 mob:py-0"
              onClick={() => enqueue(src.result.source_id, src.result.manga_id, chosen, true)}
            >
              Перекачать с {sourceName(src.result.source_id)} · {chosen.length} гл.
            </Button>
          )}
          <Button
            variant="primary"
            className="whitespace-nowrap mob:h-11 mob:flex-[1_0_auto] mob:py-0"
            disabled={!src || chosen.length === 0}
            onClick={() => {
              if (!src) return;
              const { source_id, manga_id } = src.result;
              if (target === HERE) enqueue(source_id, manga_id, chosen);
              else void send(target, source_id, manga_id, keysOf(chosen), branch === "auto" ? null : branch || null);
            }}
          >
            <span className="mob:hidden">Скачать выбранное</span>
            <span className="hidden mob:inline">Скачать</span>
          </Button>
        </span>
      </footer>
    </>
  );
}

function SourceCard({ s, best, on, error, onPick }: { s: SourceMatch; best?: SourceMatch; on: boolean; error?: string; onPick: (id: string) => void }) {
  const n = s.chapters_count;
  const off = n === 0;
  const diff = best?.chapters_count != null && n != null ? n - best.chapters_count : null;
  // D65 п.7: склейка поиска идёт по названию — название с сайта и обложка
  // показывают, тот ли это тайтл (у тёзки другие оригинал и обложка).
  const names = [...new Set([s.result.title, ...s.result.alt_titles])].filter(Boolean).slice(0, 3).join(" · ");
  return (
    <button
      type="button"
      role="radio"
      aria-checked={on}
      disabled={off}
      onClick={() => onPick(s.result.source_id)}
      className={clsx(
        "grid w-full cursor-pointer grid-cols-[18px_30px_minmax(0,1fr)_auto] items-center gap-2.5 border-2 px-3 py-2.5 text-left disabled:cursor-not-allowed disabled:opacity-55",
        on ? "border-rule bg-panel shadow-[3px_3px_0_var(--accent)]" : "border-rule-soft [@media(hover:hover)]:enabled:hover:border-dim",
      )}
    >
      <span aria-hidden="true" className={clsx("h-3 w-3 border-2 border-rule", on && "bg-accent")} />
      <Cover title={s.result.title} src={s.result.cover} label={0} thin className="w-[30px]" />
      <span className="min-w-0">
        <b className="block truncate">{sourceName(s.result.source_id)}</b>
        <span className="num text-[11px] text-dim">
          {n == null ? "уточняю…" : off ? `0 гл.${error ? ` · ${error.toLowerCase()}` : ""}` : `${n} ${s === best ? "уник. гл." : "гл."}`}
        </span>
        {names && (
          <span className="block truncate text-[11px] text-fg-2" title={names}>
            {names}
          </span>
        )}
      </span>
      {s === best ? <Chip tone="ok">лучший</Chip> : error && AUTH.test(error) ? <Chip tone="lock">нужен вход</Chip> : off ? <Chip>—</Chip> : diff != null && diff < 0 ? <Chip>{diff}</Chip> : null}
    </button>
  );
}

function Seg({ on, onClick, title, sub, mono }: { on: boolean; onClick: () => void; title: string; sub: string; mono?: boolean }) {
  return (
    <button
      type="button"
      role="radio"
      aria-checked={on}
      onClick={onClick}
      className={clsx("flex cursor-pointer flex-col gap-0.5 border-2 px-3 py-2 text-left text-[13px]", on ? "border-rule bg-panel" : "border-rule-soft")}
    >
      <b>{title}</b>
      <span className={clsx("text-[11px] text-dim", mono && "num")}>{sub}</span>
    </button>
  );
}

type Row = { kind: "vol"; volume: string } | { kind: "ch"; c: ChapterInfo };

/** Главы по томам; список виртуальный (тайтлы бывают на 1000+ глав). */
function ChapterList({ m, chapters, ids, onToggle }: { m: TitleModel; chapters: ChapterInfo[]; ids: Set<string>; onToggle: (c: ChapterInfo) => void }) {
  const inv = useInventoryTitle(m.uid);
  const devices = useDevices();
  const here = useHere();
  const parent = useRef<HTMLDivElement>(null);
  const rows: Row[] = byVolume(chapters).flatMap((g) => [{ kind: "vol" as const, volume: g.volume }, ...g.chapters.map((c) => ({ kind: "ch" as const, c }))]);
  const v = useVirtualizer({ count: rows.length, getScrollElement: () => parent.current, estimateSize: (i) => (rows[i]?.kind === "vol" ? 30 : 37), overscan: 12 });
  const maxLocal = Math.max(0, ...[...m.localKeys].map((k) => Number(k.split("-")[1]) || 0));
  const others = (inv.data ?? []).filter((e) => !e.this_device).map((e) => ({ id: e.device_id, keys: new Set(e.keys) }));

  const status = (c: ChapterInfo) => {
    if (c.paid) return <Chip tone="lock">платная</Chip>;
    if (m.localKeys.has(keyOf(c))) return <Chip tone="ok">{here.chip}</Chip>;
    const dev = others.find((e) => e.keys.has(canonKey(c)));
    if (dev) return <Chip tone="other">{onDevice(devices.data?.find((d) => d.id === dev.id))}</Chip>;
    if (Number(c.number) > maxLocal && maxLocal > 0) return <Chip tone="go">новая</Chip>;
    return null;
  };

  // Список тянется на всю высоту колонки (её задаёт столбец источников), но
  // не меньше 430px; absolute-прокрутка не влияет на высоту строки сетки —
  // скроллится список, а не страница.
  return (
    <div className="relative min-h-[430px] flex-1">
      <div ref={parent} className="absolute inset-0 overflow-y-auto">
        <div className="relative" style={{ height: v.getTotalSize() }}>
          {v.getVirtualItems().map((it) => {
            const r = rows[it.index]!;
            const style = { transform: `translateY(${it.start}px)` };
            if (r.kind === "vol")
              return (
                <div key={it.key} style={style} className="eyebrow absolute inset-x-0 top-0 border-b border-rule-soft bg-bg-deep px-3 pt-2.5 pb-1.5">
                  {r.volume ? `Том ${r.volume}` : "Без тома"}
                </div>
              );
            const c = r.c;
            return (
              <label
                key={it.key}
                style={style}
                className={clsx("absolute inset-x-0 top-0 grid grid-cols-[20px_70px_minmax(0,1fr)_auto] items-center gap-3 border-b border-rule-soft px-3 py-2 text-[13px]", c.paid ? "cursor-not-allowed opacity-70" : "cursor-pointer")}
              >
                <input type="checkbox" checked={ids.has(c.chapter_id)} disabled={c.paid} onChange={() => onToggle(c)} aria-label={`Глава ${c.number}`} className="h-4 w-4 accent-[var(--accent)]" />
                <span className="num">гл. {c.number}</span>
                <span className="truncate text-fg-2">{c.name || "Без имени"}</span>
                {status(c)}
              </label>
            );
          })}
        </div>
      </div>
    </div>
  );
}
