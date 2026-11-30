// «Моё» (UI-SPEC § 5, макет Mine): слияние Библиотеки и Кабинета v2 —
// сводка цифрами, фильтры (в адресе), поиск, сортировка, сетка обложек,
// «Проверить новые главы», «Докачать недостающее» с планом и подтверждением.
import NumberFlow from "@number-flow/react";
import clsx from "clsx";
import { Play } from "lucide-react";
import { Dialog } from "radix-ui";
import { useState } from "react";
import { toast } from "sonner";
import { Link, useLocation, useSearch } from "wouter";
import { downloads, queryClient } from "../app/runtime";
import { Bar } from "../components/Bar";
import { Button } from "../components/Button";
import { Cover } from "../components/Cover";
import { call, has } from "../ipc/api";
import { useAutoOutcomes, useDevices, useHere, useInventoryAll, useLibraryDetails, useNoDirTitles, useOutputRoot, useSettings, useTracker } from "../ipc/queries";
import type { DeviceView, InvEntry, LibraryTitle, LibraryTitleDetail, NoDirTitle, RestoreJob } from "../ipc/types";
import { onDevice } from "../lib/remote";
import { visible } from "../lib/adult";
import { ago, plural } from "../lib/format";
import { readTarget } from "../lib/reading";
import { missingKeys, needsRestore } from "../lib/restore";
import { useUi } from "../state/ui";

interface Item {
  key: string;
  title: string;
  cover: string;
  lib?: { title: LibraryTitle; detail: LibraryTitleDetail };
  /** На этом ПК глав нет, а на другом устройстве есть (S4). */
  remote?: { entry: InvEntry; device?: DeviceView };
  /** Тайтл аккаунта без папки на этом ПК (S1, D60): прогресс и «отслеживаю» с других устройств. */
  acct?: NoDirTitle;
  adult?: boolean | null;
}

const FILTERS = [
  ["all", "Все"],
  ["reading", "Читаю"],
  ["tracked", "Отслеживаю"],
  ["bookmarks", "Закладки"],
  ["done", "Прочитано"],
  ["away", "Не на этом ПК"],
] as const;
type Filter = (typeof FILTERS)[number][0];

const readCount = (i: Item) => Object.keys(i.lib?.detail.state.read ?? {}).length;
const total = (i: Item) => i.lib?.detail.chapters.length ?? 0;
const isDone = (i: Item) => total(i) > 0 && readCount(i) >= total(i);
const test: Record<Filter, (i: Item) => boolean> = {
  all: () => true,
  reading: (i) => (!!i.lib?.detail.state.progress && !isDone(i)) || !!i.acct?.progress,
  tracked: (i) => !!i.lib?.detail.state.tracked?.value || !!i.acct?.tracked,
  bookmarks: (i) => Object.keys(i.lib?.detail.state.bookmarks ?? {}).length > 0,
  done: isDone,
  away: (i) => !i.lib || total(i) === 0,
};
const progressAt = (i: Item) => i.lib?.detail.state.progress?.updated_at ?? i.acct?.progress?.updated_at ?? 0;

export function Mine() {
  const params = new URLSearchParams(useSearch());
  const [, navigate] = useLocation();
  const filter = (params.get("f") as Filter) ?? "all";
  const [q, setQ] = useState("");
  const [sort, setSort] = useState<"recent" | "name" | "progress">("recent");
  const lib = useLibraryDetails();
  const inv = useInventoryAll();
  const nodir = useNoDirTitles();
  const devices = useDevices();
  const auto = useAutoOutcomes();
  const adult = useSettings().data?.adult ?? false;
  const here = useHere();

  const local: Item[] = lib.items.map((x) => {
    const uid = x.detail.meta?.uid;
    const e = uid ? inv.data?.[uid]?.find((v) => !v.this_device && v.count > 0) : undefined;
    return {
      key: x.title.dir,
      title: x.title.title,
      cover: x.detail.meta?.cover_url || x.title.cover_url,
      lib: x,
      adult: x.title.adult,
      remote: e && { entry: e, device: devices.data?.find((d) => d.id === e.device_id) },
    };
  });
  // Тайтлы без папки на ПК: из аккаунта (titles_without_dir, S1) и из инвентаря
  // других устройств (S4) — одна плитка на uid.
  const localUids = new Set(lib.items.map((x) => x.detail.meta?.uid).filter(Boolean));
  const elsewhere = (uid: string) => {
    const e = inv.data?.[uid]?.find((v) => !v.this_device && v.count > 0);
    return e && { entry: e, device: devices.data?.find((d) => d.id === e.device_id) };
  };
  const fromAccount: Item[] = (nodir.data ?? [])
    .filter((a) => !localUids.has(a.uid))
    .map((a) => ({ key: `remote:${a.uid}`, title: a.title, cover: a.cover_url, acct: a, adult: a.adult, remote: elsewhere(a.uid) }));
  const known = new Set([...localUids, ...fromAccount.map((i) => i.acct!.uid)]);
  const remote: Item[] = Object.entries(inv.data ?? {}).flatMap(([uid, list]): Item[] => {
    const e = known.has(uid) ? undefined : list.find((v) => !v.this_device && v.count > 0 && v.title);
    return e ? [{ key: `remote:${uid}`, title: e.title!, cover: e.cover_url ?? "", remote: { entry: e, device: devices.data?.find((d) => d.id === e.device_id) } }] : [];
  });
  remote.push(...fromAccount);
  const all = visible([...local, ...remote], adult);
  // +N новых глав из итогов автоскачки (tracker://auto).
  const badge = (i: Item) => (auto.data ?? []).find((o) => o.uid === i.lib?.detail.meta?.uid && o.action === "download")?.count ?? 0;

  const shown = all
    .filter(test[filter])
    .filter((i) => i.title.toLowerCase().includes(q.trim().toLowerCase()))
    .sort((a, b) =>
      sort === "name"
        ? a.title.localeCompare(b.title, "ru")
        : sort === "progress"
          ? readCount(b) / (total(b) || 1) - readCount(a) / (total(a) || 1)
          : progressAt(b) - progressAt(a),
    );

  const stats: [number, string][] = [
    [local.length, plural(local.length, ["тайтл", "тайтла", "тайтлов"]).split(" ")[1]!],
    [local.reduce((s, i) => s + total(i), 0), `глав ${here.short}`],
    [local.reduce((s, i) => s + readCount(i), 0), "прочитано"],
    [local.reduce((s, i) => s + Object.keys(i.lib!.detail.state.bookmarks).length, 0), "закладок"],
    [local.filter(test.tracked).length, "отслеживаю"],
  ];

  return (
    <div className="flex flex-col gap-6 px-9 pt-7 pb-9 mob:gap-5 mob:px-4 mob:pt-4">
      <header className="flex flex-wrap items-center gap-3">
        <h1 className="font-display m-0 mr-auto text-[40px] leading-none mob:text-[32px] font-normal">Моё</h1>
        <CheckNow />
        <Restore items={local} />
      </header>

      <div className="rise flex self-start border-2 border-rule mob:flex-wrap mob:self-stretch">
        {stats.map(([n, l], k) => (
          <div key={l} className="flex flex-col gap-1 border-r-2 border-rule-soft px-4 py-2.5 last:border-r-0 mob:min-w-[30%] mob:flex-1 mob:px-2.5 mob:py-2">
            <b className={clsx("font-display text-[28px] leading-none font-normal mob:text-[20px]", k === stats.length - 1 && "text-accent-2-fg")}>
              <NumberFlow value={n} locales="ru-RU" />
            </b>
            <span className="eyebrow">{l}</span>
          </div>
        ))}
      </div>

      <div className="flex flex-wrap items-center gap-2">
        <div role="tablist" aria-label="Фильтр" className="flex flex-wrap gap-1.5">
          {FILTERS.map(([id, label]) => {
            const n = id === "all" ? 0 : all.filter(test[id]).length;
            return (
              <button
                key={id}
                type="button"
                role="tab"
                aria-selected={filter === id}
                onClick={() => navigate(id === "all" ? "/mine" : `/mine?f=${id}`, { replace: true })}
                className={clsx("cursor-pointer border-2 px-3 py-1.5 text-[13px] font-semibold", filter === id ? "border-rule bg-fg text-bg" : "border-rule-soft text-fg-2")}
              >
                {id === "away" ? `Не ${here.at}` : label}
                {n > 0 && <span className="num font-normal"> · {n}</span>}
              </button>
            );
          })}
        </div>
        <input
          value={q}
          onChange={(e) => setQ(e.target.value)}
          placeholder="в моём…"
          aria-label="Искать в моём"
          className="ml-auto w-48 mob:ml-0 mob:w-auto mob:min-w-0 mob:flex-1 border-2 border-rule-soft bg-bg-deep px-3 py-1.5 text-[13px] text-fg"
        />
        <label className="num flex items-center gap-1 text-[12px] text-dim">
          сорт.:
          <select value={sort} onChange={(e) => setSort(e.target.value as typeof sort)} className="cursor-pointer bg-transparent text-fg-2">
            <option value="recent">недавние</option>
            <option value="name">по названию</option>
            <option value="progress">по прогрессу</option>
          </select>
        </label>
      </div>

      {filter === "bookmarks" ? (
        <Bookmarks items={shown} />
      ) : shown.length === 0 ? (
        <p className="text-dim">{lib.pending ? "Сканирую библиотеку…" : all.length ? "Здесь пусто — попробуйте другой фильтр." : "Пока пусто — найдите тайтл и скачайте главы."}</p>
      ) : (
        <ul className="m-0 grid list-none grid-cols-6 gap-4 p-0 max-lg:grid-cols-4 mob:grid-cols-2 mob:gap-3">
          {shown.map((i) => (
            <Tile key={i.key} i={i} badge={badge(i)} />
          ))}
        </ul>
      )}
      <TrackerErrors />
    </div>
  );
}

function Tile({ i, badge }: { i: Item; badge: number }) {
  const t = total(i);
  const r = readCount(i);
  const p = i.lib?.detail.state.progress;
  const away = !i.lib || t === 0;
  const ap = i.acct?.progress;
  const there = i.remote && `${onDevice(i.remote.device)} ${i.remote.entry.label}`;
  const cap = there && away
    ? there
    : ap
      ? `читал: гл. ${ap.chapter.slice(ap.chapter.indexOf("-") + 1)}, стр. ${ap.page + 1}`
      : i.acct
        ? "в аккаунте · не скачано"
    : t === 0
      ? "не скачано · из v2"
      : isDone(i)
        ? "прочитано"
        : `${r} / ${t}${p ? ` · стр. ${p.page + 1}` : ""}`;
  const uid = i.acct?.uid ?? (i.key.startsWith("remote:") ? i.key.slice(7) : "");
  // «Читать/Продолжить» прямо с карточки — только если главы скачаны здесь.
  const read = i.lib ? readTarget(i.key, i.lib.detail) : null;
  const href = i.lib
    ? `/title?dir=${encodeURIComponent(i.key)}`
    : uid && has("state_by_uid")
      ? `/title?uid=${encodeURIComponent(uid)}`
      : `/search?q=${encodeURIComponent(i.title)}`;
  return (
    <li className="relative">
      <Link href={href} className="group flex flex-col gap-1.5 text-fg no-underline">
        <div className="relative">
          <Cover title={i.title} src={i.cover} dim={away} className="[@media(hover:hover)]:group-hover:shadow-[4px_4px_0_var(--accent)]" />
          {badge > 0 && <em className="num absolute top-1.5 right-1.5 border-2 border-rule bg-accent-2 px-1.5 text-[11px] font-semibold text-[#0a0b0f] not-italic">+{badge}</em>}
        </div>
        {!away && <Bar thin value={t ? r / t : 0} label={`Прочитано ${r} из ${t}`} className={isDone(i) ? "[&>i]:bg-ok" : undefined} />}
        <span className="text-[13px] leading-tight font-semibold">{i.title}</span>
        <span className={clsx("num text-[11px]", isDone(i) ? "text-ok" : away && (i.remote || i.acct) ? "text-link" : "text-dim")}>{cap}</span>
        {there && !away && <span className="num text-[11px] text-link">{there}</span>}
      </Link>
      {read && (
        // Отдельная ссылка поверх обложки (вложенные <a> недопустимы); слой — по размеру обложки 3:4.
        <div className="pointer-events-none absolute inset-x-0 top-0 aspect-[3/4]">
          <Link
            href={read.href}
            title={read.label}
            aria-label={`${read.resume ? "Продолжить" : "Читать"} «${i.title}»: ${read.chapter}`}
            className="num pointer-events-auto absolute top-1.5 left-1.5 flex h-9 items-center gap-1.5 border-2 border-rule bg-accent px-2.5 text-[12px] font-semibold text-accent-fg no-underline shadow-[2px_2px_0_var(--rule)] mob:h-10 mob:px-2 [@media(hover:hover)]:hover:-translate-px"
          >
            <Play size={13} fill="currentColor" aria-hidden="true" />
            {read.chapter}
          </Link>
        </div>
      )}
    </li>
  );
}

function Bookmarks({ items }: { items: Item[] }) {
  const rows = items.flatMap((i) =>
    Object.entries(i.lib?.detail.state.bookmarks ?? {}).map(([k, b]) => {
      const ch = i.lib!.detail.chapters.find((c) => c.key === b.chapter);
      return { k: i.key + k, i, b, ch };
    }),
  );
  if (rows.length === 0) return <p className="text-dim">Закладок пока нет — ставятся в читалке.</p>;
  return (
    <ul className="m-0 flex list-none flex-col p-0">
      {rows.map(({ k, i, b, ch }) => (
        <li key={k} className="border-b border-rule-soft">
          <Link
            href={`/read?dir=${encodeURIComponent(i.key)}&ch=${encodeURIComponent(ch?.dir ?? "")}&p=${b.page}`}
            className="flex items-center gap-3 py-2.5 text-fg no-underline"
          >
            <b className="min-w-0 flex-1 truncate">{i.title}</b>
            <span className="num text-[12px] text-fg-2">
              гл. {ch?.number ?? b.chapter} · стр. {b.page + 1}
            </span>
            {b.note && <span className="truncate text-[12px] text-dim">{b.note}</span>}
          </Link>
        </li>
      ))}
    </ul>
  );
}

function CheckNow() {
  const root = useOutputRoot();
  const tracker = useTracker();
  const running = tracker.data?.running ?? false;
  const check = async () => {
    try {
      await call("tracker_check_now", { outputRoot: root });
      toast("Проверка закончена");
    } catch (e) {
      toast.error(String(e)); // в т.ч. «Проверка уже идёт.»
    }
    void queryClient.invalidateQueries({ queryKey: ["tracker"] });
    void queryClient.invalidateQueries({ queryKey: ["library"] });
  };
  const last = tracker.data?.last_run;
  return (
    <Button disabled={running} onClick={() => void check()} className="mob:px-3 mob:py-2 mob:text-[13px]" title={last ? `проверено ${ago(last * 1000)}` : "ещё не проверял"}>
      {running ? "Проверяю…" : "Проверить новые главы"}
    </Button>
  );
}

/** План с подтверждением, как в Кабинете v2: строим план → «J заданий, C гл.» → в очередь. */
function Restore({ items }: { items: Item[] }) {
  const root = useOutputRoot();
  const setUi = useUi((s) => s.set);
  const need = items.filter((i) => i.lib && needsRestore(i.lib.detail));
  const lost = need.reduce((s, i) => s + missingKeys(i.lib!.detail).length, 0);
  const [plan, setPlan] = useState<{ jobs: RestoreJob[]; errors: string[] } | null>(null);
  const [busy, setBusy] = useState(false);

  const build = async () => {
    setBusy(true);
    const jobs: RestoreJob[] = [];
    const errors: string[] = [];
    for (const i of need) {
      try {
        const p = await call("plan_restore", { outputRoot: root, dir: i.key });
        jobs.push(...p.jobs);
        errors.push(...p.errors);
      } catch (e) {
        errors.push(`${i.title}: ${String(e)}`);
      }
    }
    setBusy(false);
    if (jobs.length === 0) return toast(errors.length ? `Докачивать нечего. Предупреждения: ${errors.join("; ")}` : "Докачивать нечего");
    setPlan({ jobs, errors });
  };
  const confirm = () => {
    downloads.enqueue(plan!.jobs.map((j) => ({ outputRoot: root, title: j.title, sourceId: j.source_id, mangaId: j.manga_id, cover: j.cover_url || null, chapters: j.chapters, adult: null })));
    setPlan(null);
    setUi({ downloads: true });
  };
  const chapters = plan?.jobs.reduce((s, j) => s + j.chapters.length, 0) ?? 0;

  return (
    <>
      <Button disabled={busy || need.length === 0} onClick={() => void build()} className="!border-accent-2 !text-accent-2-fg mob:px-3 mob:py-2 mob:text-[13px]">
        {busy ? "Строю план…" : `Докачать недостающее${lost ? ` · ${lost} гл.` : ""}`}
      </Button>
      <Dialog.Root open={!!plan} onOpenChange={(o) => !o && setPlan(null)}>
        <Dialog.Portal>
          <Dialog.Overlay className="fixed inset-0 z-40 bg-black/55" />
          <Dialog.Content className="fixed top-1/3 left-1/2 z-50 flex w-[440px] mob:w-[calc(100%-32px)] -translate-x-1/2 flex-col gap-4 border-2 border-rule bg-panel p-6 shadow-[6px_6px_0_var(--accent)]">
            <Dialog.Title className="font-display m-0 text-[22px] font-normal">Докачать недостающее</Dialog.Title>
            <Dialog.Description className="m-0 text-fg-2">
              В очередь: {plural(plan?.jobs.length ?? 0, ["задание", "задания", "заданий"])}, {plural(chapters, ["глава", "главы", "глав"])}.
            </Dialog.Description>
            {plan && plan.errors.length > 0 && <p className="m-0 text-[13px] text-warn">Предупреждения: {plan.errors.join("; ")}</p>}
            <div className="flex justify-end gap-2.5">
              <Button onClick={() => setPlan(null)}>Отмена</Button>
              <Button variant="primary" onClick={confirm}>
                В очередь
              </Button>
            </div>
          </Dialog.Content>
        </Dialog.Portal>
      </Dialog.Root>
    </>
  );
}

function TrackerErrors() {
  const tracker = useTracker();
  const errs = (tracker.data?.reports ?? []).flatMap((r) => r.errors.map((e) => `${r.title || r.dir}: ${e}`));
  if (errs.length === 0) return null;
  return (
    <details className="text-[13px]">
      <summary className="cursor-pointer text-warn">Ошибки последней проверки ({errs.length})</summary>
      <ul className="m-0 mt-2 pl-5 text-dim">
        {errs.map((e) => (
          <li key={e}>{e}</li>
        ))}
      </ul>
    </details>
  );
}
