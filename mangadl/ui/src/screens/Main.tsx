// Главная (UI-SPEC § 5, макет Main): «Продолжить чтение» (герой, единственная
// розовая тень экрана) → «Вышли новые главы» → «Недавно смотрел».
import NumberFlow from "@number-flow/react";
import { toast } from "sonner";
import { Link, useLocation } from "wouter";
import { useEffect } from "react";
import { downloads, queryClient } from "../app/runtime";
import { Bar } from "../components/Bar";
import { Button } from "../components/Button";
import { Chip } from "../components/Chip";
import { Cover } from "../components/Cover";
import { call } from "../ipc/api";
import { useAutoOutcomes, useDevices, useHere, useInventoryAll, useLibraryDetails, useNoDirTitles, useOutputRoot, useRecent, useSettings, useTracker } from "../ipc/queries";
import type { DeviceView, FeedItem, InvEntry, LibraryTitle, LibraryTitleDetail, NoDirTitle, RecentValue, TrackReport } from "../ipc/types";
import { onDevice } from "../lib/remote";
import { visible } from "../lib/adult";
import { dedupeRecent, type KnownTitle } from "../lib/recent";
import { ago, plural, range } from "../lib/format";
import { readTarget } from "../lib/reading";
import { useDownloadsState } from "../state/downloads";

type Item = { title: LibraryTitle; detail: LibraryTitleDetail };

const sources = (id: string) => ({ mangalib: "MangaLib", remanga: "ReManga", senkuro: "Senkuro" })[id] ?? id;

export function Main() {
  const tracker = useTracker();
  const lib = useLibraryDetails();
  const adult = useSettings().data?.adult ?? false;
  const items = visible(
    lib.items.map((i) => ({ ...i, adult: i.title.adult })),
    adult,
  );
  const last = tracker.data?.last_run;

  return (
    <div className="flex flex-col gap-[30px] px-9 pt-7 pb-9 mob:gap-6 mob:px-4 mob:pt-4">
      <header className="flex flex-wrap items-baseline justify-between gap-4">
        <h1 className="font-display m-0 text-[40px] leading-none font-normal mob:text-[32px]">Главная</h1>
        <span className="num text-[12px] text-dim">
          {tracker.data?.running ? "трекер · проверяю…" : last ? `трекер · проверено ${ago(last * 1000)}` : "трекер · ещё не проверял"}
        </span>
      </header>

      <section className="grid grid-cols-[minmax(0,1.35fr)_minmax(0,1fr)] gap-7 max-[1180px]:grid-cols-1">
        <Continue items={items} pending={lib.pending} />
        <NewChapters items={items} reports={tracker.data?.reports ?? []} adult={adult} />
      </section>

      <Recent library={items} adult={adult} />
    </div>
  );
}

/** Главы тайтла на других устройствах (inventory_all S4). */
function useElsewhere(uid: string | undefined): { entry: InvEntry; device?: DeviceView }[] {
  const inv = useInventoryAll();
  const devices = useDevices();
  return (uid ? (inv.data?.[uid] ?? []) : [])
    .filter((e) => !e.this_device && e.count > 0)
    .map((entry) => ({ entry, device: devices.data?.find((d) => d.id === entry.device_id) }));
}

function Continue({ items, pending }: { items: Item[]; pending: boolean }) {
  const [, navigate] = useLocation();
  const here = useHere();
  const cur = items
    .filter((i) => i.detail.state.progress)
    .sort((a, b) => b.detail.state.progress!.updated_at - a.detail.state.progress!.updated_at)[0];

  // Тайтл аккаунта без папки на этом ПК (S1, D60): читали на другом устройстве позже.
  const adult = useSettings().data?.adult ?? false;
  const nd = visible(useNoDirTitles().data ?? [], adult)
    .filter((a) => a.progress)
    .sort((a, b) => b.progress!.updated_at - a.progress!.updated_at)[0];
  const ndNewer = !!nd && (!cur || nd.progress!.updated_at > cur.detail.state.progress!.updated_at);
  const elsewhere = useElsewhere(ndNewer ? nd?.uid : cur?.detail.meta?.uid);
  if (ndNewer) return <NoDirHero a={nd!} elsewhere={elsewhere} />;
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
  const pageOf = ch ? `стр. ${p.page + 1} / ${ch.pages}` : `стр. ${p.page + 1}`;
  const where = ch ? [ch.volume && `том ${ch.volume}`, `глава ${ch.number}`].filter(Boolean).join(" · ") : p.chapter;
  // Глава прогресса могла прийти синком и не лежать здесь — тогда ближайшая скачанная.
  const read = readTarget(t.dir, d);

  return (
    <article className="rise flex gap-[22px] border-2 border-rule bg-panel p-[22px] shadow-[6px_6px_0_var(--accent-2)] mob:gap-4 mob:p-4">
      <Cover title={t.title} src={t.cover_url} label={26} className="w-[170px] mob:w-[104px] mob:shrink-0 mob:self-start" />
      <div className="flex min-w-0 flex-col gap-3">
        <span className="eyebrow">Продолжить чтение</span>
        <h2 className="font-display m-0 text-[30px] leading-[1.05] font-normal mob:text-[22px]">{t.title}</h2>
        <span className="num text-[13px] text-fg-2">
          {where} · {pageOf}
        </span>
        <Bar value={ch ? (p.page + 1) / ch.pages : 0} label="Прочитано в главе" className="w-full max-w-[340px]" />
        <span className="flex flex-wrap gap-2">
          {nums.length > 0 && <Chip tone="ok">{here.short} гл. {range(Math.min(...nums), Math.max(...nums))}</Chip>}
          {elsewhere.map(({ entry, device }) => (
            <Chip key={entry.device_id} tone="other">
              {onDevice(device)} {entry.label}
            </Chip>
          ))}
        </span>
        <span className="mt-auto flex flex-wrap gap-2.5">
          {read && (
            <Button variant="primary" onClick={() => navigate(read.href)}>
              {read.resume ? "Продолжить" : read.label}
            </Button>
          )}
          <Button onClick={() => navigate(`/title?dir=${encodeURIComponent(t.dir)}`)}>К главам</Button>
        </span>
      </div>
    </article>
  );
}

/** «Продолжить чтение» для тайтла без глав на этом ПК: читалки нет, ведём в тайтл. */
function NoDirHero({ a, elsewhere }: { a: NoDirTitle; elsewhere: { entry: InvEntry; device?: DeviceView }[] }) {
  const [, navigate] = useLocation();
  const here = useHere();
  const p = a.progress!;
  return (
    <article className="rise flex gap-[22px] border-2 border-rule bg-panel p-[22px] shadow-[6px_6px_0_var(--accent-2)] mob:gap-4 mob:p-4">
      <Cover title={a.title} src={a.cover_url} label={26} className="w-[170px] mob:w-[104px] mob:shrink-0 mob:self-start" />
      <div className="flex min-w-0 flex-col gap-3">
        <span className="eyebrow">Продолжить чтение</span>
        <h2 className="font-display m-0 text-[30px] leading-[1.05] font-normal mob:text-[22px]">{a.title}</h2>
        <span className="num text-[13px] text-fg-2">
          глава {p.chapter.slice(p.chapter.indexOf("-") + 1)} · стр. {p.page + 1} · {ago(p.updated_at * 1000)}
        </span>
        <span className="flex flex-wrap gap-2">
          <Chip>{here.at} глав нет</Chip>
          {elsewhere.map(({ entry, device }) => (
            <Chip key={entry.device_id} tone="other">
              {onDevice(device)} {entry.label}
            </Chip>
          ))}
        </span>
        <span className="mt-auto flex flex-wrap gap-2.5">
          <Button variant="primary" onClick={() => navigate(`/title?uid=${encodeURIComponent(a.uid)}`)}>
            К тайтлу
          </Button>
        </span>
      </div>
    </article>
  );
}

/**
 * Итоги автоскачки за сессию (tracker://auto S4: сервер подсказал или клиентский
 * таймер нашёл) + отчёты ручной проверки «Проверить сейчас» из трея.
 */
function useNewChapters(items: Item[], reports: TrackReport[]): FeedItem[] {
  const auto = useAutoOutcomes();
  const fromAuto: FeedItem[] = (auto.data ?? [])
    .filter((o) => o.count > 0)
    .flatMap((o) => {
      const it = items.find((i) => i.detail.meta?.uid === o.uid);
      if (!it) return [];
      const status: FeedItem["status"] = o.action === "download" ? "downloaded" : "notify";
      return [{ dir: it.title.dir, title: o.title || it.title.title, cover_url: it.title.cover_url, source_id: Object.keys(it.detail.meta?.sources ?? {})[0] ?? "", chapters_label: `+${plural(o.count, ["глава", "главы", "глав"])}`, status, adult: it.title.adult ?? undefined }];
    });
  const fromReports: FeedItem[] = reports
    .filter((r) => r.new_chapters > 0 && !fromAuto.some((f) => f.dir === r.dir))
    .map((r) => ({
      dir: r.dir,
      title: r.title,
      cover_url: "",
      source_id: Object.keys(items.find((i) => i.title.dir === r.dir)?.detail.meta?.sources ?? {})[0] ?? "",
      chapters_label: `+${plural(r.new_chapters, ["глава", "главы", "глав"])}`,
      status: r.downloaded >= r.new_chapters ? "downloaded" : "pending",
    }));
  const order = { downloaded: 0, pending: 1, notify: 2 } as const;
  return [...fromAuto, ...fromReports].sort((a, b) => order[a.status] - order[b.status]);
}

function NewChapters({ items, reports, adult }: { items: Item[]; reports: TrackReport[]; adult: boolean }) {
  const list = visible(useNewChapters(items, reports), adult);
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

function recentCaption(v: RecentValue, lib: Item | undefined, other: { entry: InvEntry; device?: DeviceView } | undefined, acct: NoDirTitle | undefined, short: string): string {
  if (lib && lib.title.chapters > 0) {
    const total = v.chapters ?? lib.title.chapters;
    const readAll = lib.title.chapters > 0 && Object.keys(lib.detail.state.read).length >= total;
    return readAll ? "прочитано" : `${short} ${lib.title.chapters} / ${total}`;
  }
  if (other) return `${onDevice(other.device)} ${other.entry.label}`;
  const ap = acct?.progress;
  if (ap) return `читал: гл. ${ap.chapter.slice(ap.chapter.indexOf("-") + 1)}, стр. ${ap.page + 1}`;
  return v.chapters ? `не скачано · ${v.chapters} гл.` : "не скачано";
}

export function Recent({ library, adult }: { library: Item[]; adult: boolean }) {
  const recent = useRecent();
  const nodir = useNoDirTitles();
  const inv = useInventoryAll();
  const devices = useDevices();
  const here = useHere();
  // Одна карточка на тайтл: записи с разных источников склеиваются (lib/recent).
  const known: KnownTitle[] = [
    ...library.map((i) => ({ id: i.detail.meta?.uid || `dir:${i.title.dir}`, title: i.detail.meta?.title ?? i.title.title, sources: i.detail.meta?.sources })),
    ...(nodir.data ?? []).map((a) => ({ id: a.uid, title: a.title })),
  ];
  const { list: uniq, stale } = dedupeRecent(recent.data ?? [], known);
  const staleKey = stale.join("\n");
  useEffect(() => {
    // Старые дубли известного тайтла из истории убираем (синкается на все устройства).
    if (!staleKey) return;
    void Promise.all(staleKey.split("\n").map((key) => call("history_remove", { kind: "recent", key })))
      .then(() => queryClient.invalidateQueries({ queryKey: ["history", "recent"] }))
      .catch(() => {});
  }, [staleKey]);
  const list = visible(uniq.map((h) => ({ ...h, adult: h.value.adult })), adult).slice(0, 6);
  if (list.length === 0) return null;
  const href = (v: RecentValue, dir?: string, uid?: string) =>
    dir ? `/title?dir=${encodeURIComponent(dir)}` : uid ? `/title?uid=${encodeURIComponent(uid)}` : `/search?q=${encodeURIComponent(v.title)}`;

  return (
    <section className="rise flex flex-col gap-3.5" style={{ ["--i" as string]: 2 }}>
      <div className="flex items-baseline justify-between">
        <h3 className="font-display m-0 text-[18px] font-normal">Недавно смотрел</h3>
        <span className="num text-[12px] text-dim">с телефона и ПК</span>
      </div>
      <div className="grid grid-cols-6 gap-4 mob:grid-cols-3 mob:gap-3">
        {list.map(({ key, value: v }) => {
          const l = library.find((i) => i.title.title === v.title);
          const acct = l ? undefined : nodir.data?.find((a) => a.title === v.title);
          // uid — у тайтлов библиотеки; без папки на ПК ищем по названию из инвентаря (S4).
          const uid = l?.detail.meta?.uid;
          const remote = (x: InvEntry) => !x.this_device && x.count > 0;
          const e = uid
            ? inv.data?.[uid]?.find(remote)
            : Object.values(inv.data ?? {}).flat().find((x) => remote(x) && x.title === v.title);
          const other = e && { entry: e, device: devices.data?.find((d) => d.id === e.device_id) };
          return (
            <Link key={key} href={href(v, l?.title.dir, acct?.uid)} className="group flex flex-col gap-1.5 text-fg no-underline">
              <Cover title={v.title} src={v.cover_url} className="[@media(hover:hover)]:group-hover:shadow-[4px_4px_0_var(--accent)]" />
              <span className="text-[13px] leading-tight font-semibold">{v.title}</span>
              <span className="num text-[11px] text-dim">{recentCaption(v, l, other, acct, here.short)}</span>
            </Link>
          );
        })}
      </div>
    </section>
  );
}
