// Главная (UI-SPEC § 5, макет Main): «Продолжить чтение» (герой, единственная
// розовая тень экрана) → «Вышли новые главы» → «Недавно смотрел».
import NumberFlow from "@number-flow/react";
import { toast } from "sonner";
import { Link, useLocation } from "wouter";
import { downloads } from "../app/runtime";
import { Bar } from "../components/Bar";
import { Button } from "../components/Button";
import { Chip } from "../components/Chip";
import { Cover } from "../components/Cover";
import { call } from "../ipc/api";
import { useFeed, useInventory, useLibraryDetails, useOutputRoot, useRecent, useSettings, useTracker } from "../ipc/queries";
import type { FeedItem, InventoryEntry, LibraryTitle, LibraryTitleDetail, RecentValue, TrackReport } from "../ipc/types";
import { visible } from "../lib/adult";
import { ago, plural, range } from "../lib/format";
import { useDownloadsState } from "../state/downloads";

type Item = { title: LibraryTitle; detail: LibraryTitleDetail };

const sources = (id: string) => ({ mangalib: "MangaLib", remanga: "ReManga", senkuro: "Senkuro" })[id] ?? id;

export function Main() {
  const tracker = useTracker();
  const lib = useLibraryDetails();
  const inv = useInventory();
  const adult = useSettings().data?.adult ?? false;
  const items = visible(
    lib.items.map((i) => ({ ...i, adult: i.title.adult })),
    adult,
  );
  const last = tracker.data?.last_run;

  return (
    <div className="flex flex-col gap-[30px] px-9 pt-7 pb-9">
      <header className="flex flex-wrap items-baseline justify-between gap-4">
        <h1 className="font-display m-0 text-[40px] leading-none font-normal">Главная</h1>
        <span className="num text-[12px] text-dim">
          {tracker.data?.running ? "трекер · проверяю…" : last ? `трекер · проверено ${ago(last * 1000)}` : "трекер · ещё не проверял"}
        </span>
      </header>

      <section className="grid grid-cols-[minmax(0,1.35fr)_minmax(0,1fr)] gap-7 max-[1180px]:grid-cols-1">
        <Continue items={items} inventory={inv.data ?? []} pending={lib.pending} />
        <NewChapters reports={tracker.data?.reports ?? []} adult={adult} />
      </section>

      <Recent library={items.map((i) => i)} inventory={inv.data ?? []} adult={adult} />
    </div>
  );
}

function Continue({ items, inventory, pending }: { items: Item[]; inventory: InventoryEntry[]; pending: boolean }) {
  const [, navigate] = useLocation();
  const cur = items
    .filter((i) => i.detail.state.progress)
    .sort((a, b) => b.detail.state.progress!.updated_at - a.detail.state.progress!.updated_at)[0];

  if (!cur) {
    return (
      <article className="rise flex flex-col justify-center gap-3 border-2 border-rule bg-panel p-[22px]">
        <span className="eyebrow">Продолжить чтение</span>
        <p className="m-0 text-fg-2">{pending ? "Смотрю библиотеку…" : "Пока нечего продолжать: найдите тайтл и скачайте главы."}</p>
        {!pending && (
          <Button variant="primary" className="self-start" onClick={() => navigate("/search")}>
            Найти мангу
          </Button>
        )}
      </article>
    );
  }

  const { title: t, detail: d } = cur;
  const p = d.state.progress!;
  const ch = d.chapters.find((c) => c.key === p.chapter);
  const nums = d.chapters.map((c) => Number(c.number)).filter(Number.isFinite);
  const other = inventory.find((e) => e.title_key === t.dir && !e.this_device && e.progress);
  const pageOf = ch ? `стр. ${p.page + 1} / ${ch.pages}` : `стр. ${p.page + 1}`;
  const where = ch ? [ch.volume && `том ${ch.volume}`, `глава ${ch.number}`].filter(Boolean).join(" · ") : p.chapter;
  const read = `/read?dir=${encodeURIComponent(t.dir)}&ch=${encodeURIComponent(ch?.dir ?? "")}&p=${p.page}`;

  return (
    <article className="rise flex gap-[22px] border-2 border-rule bg-panel p-[22px] shadow-[6px_6px_0_var(--accent-2)]">
      <Cover title={t.title} src={t.cover_url} label={26} className="w-[170px]" />
      <div className="flex min-w-0 flex-col gap-3">
        <span className="eyebrow">Продолжить чтение</span>
        <h2 className="font-display m-0 text-[30px] leading-[1.05] font-normal">{t.title}</h2>
        <span className="num text-[13px] text-fg-2">
          {where} · {pageOf}
        </span>
        <Bar value={ch ? (p.page + 1) / ch.pages : 0} label="Прочитано в главе" className="w-full max-w-[340px]" />
        <span className="flex flex-wrap gap-2">
          {nums.length > 0 && <Chip tone="ok">на ПК гл. {range(Math.min(...nums), Math.max(...nums))}</Chip>}
          {other?.progress && (
            <Chip>
              {other.device}: стр. {other.progress.page + 1} · {ago(other.progress.at)}
            </Chip>
          )}
        </span>
        <span className="mt-auto flex flex-wrap gap-2.5">
          <Button variant="primary" onClick={() => navigate(read)}>
            Продолжить
          </Button>
          <Button onClick={() => navigate(`/title?dir=${encodeURIComponent(t.dir)}`)}>К главам</Button>
        </span>
      </div>
    </article>
  );
}

/** Лента S3 там, где она есть; иначе — отчёты клиентского трекера v2. */
function useNewChapters(reports: TrackReport[]): FeedItem[] {
  const feed = useFeed();
  if (feed.data) return feed.data;
  return reports
    .filter((r) => r.new_chapters > 0)
    .map((r) => ({
      dir: r.dir,
      title: r.title,
      cover_url: "",
      source_id: "",
      chapters_label: `+${plural(r.new_chapters, ["глава", "главы", "глав"])}`,
      status: r.downloaded >= r.new_chapters ? "downloaded" : "pending",
    }));
}

function NewChapters({ reports, adult }: { reports: TrackReport[]; adult: boolean }) {
  const list = visible(useNewChapters(reports), adult);
  return (
    <section className="rise flex min-w-0 flex-col" style={{ ["--i" as string]: 1 }}>
      <div className="flex items-baseline justify-between border-b-2 border-rule pb-2">
        <h3 className="font-display m-0 text-[18px] font-normal">Вышли новые главы</h3>
        <span className="num text-[12px] text-accent-2-fg">
          <NumberFlow value={list.length} /> {plural(list.length, ["тайтл", "тайтла", "тайтлов"]).split(" ")[1]}
        </span>
      </div>
      {list.length === 0 && <p className="py-3 text-dim">Новых глав нет — трекер проверит снова сам.</p>}
      {list.slice(0, 4).map((f, i, a) => (
        <div key={f.dir} className={`flex items-center gap-3.5 py-2.5 ${i < a.length - 1 ? "border-b border-rule-soft" : ""}`}>
          <Cover title={f.title} src={f.cover_url} label={0} thin className="w-[38px]" />
          <Link href={`/title?dir=${encodeURIComponent(f.dir)}`} className="min-w-0 flex-1 text-fg no-underline">
            <div className="truncate font-semibold">{f.title}</div>
            <div className="num text-[11px] text-dim">
              {f.source_id && `${sources(f.source_id)} · `}
              {f.chapters_label}
            </div>
          </Link>
          <FeedStatus item={f} />
        </div>
      ))}
    </section>
  );
}

function FeedStatus({ item }: { item: FeedItem }) {
  const root = useOutputRoot();
  const job = useDownloadsState(downloads, (s) => (s.job?.title === item.title ? s.job : null));
  const queued = useDownloadsState(downloads, (s) => s.queue.some((t) => t.title === item.title));
  if (item.status === "downloaded") return <Chip tone="ok">скачано</Chip>;
  if (item.status === "notify") return <Chip>только уведомить</Chip>;
  if (job || queued) {
    const p = job?.progress;
    return <Chip tone="go">{p ? `качается ${p.chapters_done + 1}/${p.chapters_total}` : job ? "качается" : "в очереди"}</Chip>;
  }
  // «Скачать» = недостающие главы тайтла (тот же план, что «Докачать» в v2).
  const start = async () => {
    try {
      const plan = await call("plan_restore", { outputRoot: root, dir: item.dir });
      if (plan.jobs.length === 0) return toast("Докачивать нечего");
      downloads.enqueue(
        plan.jobs.map((j) => ({ outputRoot: root, title: j.title, sourceId: j.source_id, mangaId: j.manga_id, cover: j.cover_url || null, chapters: j.chapters, adult: item.adult ?? null, origin: "трекер" })),
      );
    } catch (e) {
      toast.error(String(e));
    }
  };
  return (
    <Button size="sm" onClick={() => void start()}>
      Скачать
    </Button>
  );
}

function recentCaption(v: RecentValue, lib: Item | undefined, inv: InventoryEntry | undefined): string {
  if (lib && lib.title.chapters > 0) {
    const total = v.chapters ?? lib.title.chapters;
    const readAll = lib.title.chapters > 0 && Object.keys(lib.detail.state.read).length >= total;
    return readAll ? "прочитано" : `на ПК ${lib.title.chapters} / ${total}`;
  }
  const r = inv?.ranges[0];
  if (inv && r) return `на ${inv.device === "телефон" ? "телефоне" : inv.device} ${range(r[0], r[1])}`;
  return v.chapters ? `не скачано · ${v.chapters} гл.` : "не скачано";
}

export function Recent({ library, inventory, adult }: { library: Item[]; inventory: InventoryEntry[]; adult: boolean }) {
  const recent = useRecent();
  const list = visible((recent.data ?? []).map((h) => ({ ...h, adult: h.value.adult })), adult).slice(0, 6);
  if (list.length === 0) return null;
  const href = (v: RecentValue, dir?: string) =>
    dir ? `/title?dir=${encodeURIComponent(dir)}` : `/search?q=${encodeURIComponent(v.title)}`;

  return (
    <section className="rise flex flex-col gap-3.5" style={{ ["--i" as string]: 2 }}>
      <div className="flex items-baseline justify-between">
        <h3 className="font-display m-0 text-[18px] font-normal">Недавно смотрел</h3>
        <span className="num text-[12px] text-dim">с телефона и ПК</span>
      </div>
      <div className="grid grid-cols-6 gap-4">
        {list.map(({ key, value: v }) => {
          const l = library.find((i) => i.title.title === v.title);
          const inv = inventory.find((e) => e.title_key === v.title && !e.this_device);
          return (
            <Link key={key} href={href(v, l?.title.dir)} className="group flex flex-col gap-1.5 text-fg no-underline">
              <Cover title={v.title} src={v.cover_url} className="[@media(hover:hover)]:group-hover:shadow-[4px_4px_0_var(--accent)]" />
              <span className="text-[13px] leading-tight font-semibold">{v.title}</span>
              <span className="num text-[11px] text-dim">{recentCaption(v, l, inv)}</span>
            </Link>
          );
        })}
      </div>
    </section>
  );
}
