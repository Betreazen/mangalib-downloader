// Тайтл (UI-SPEC § 5, D29; макеты Title/TitleMore): главная кнопка «Скачать
// всё» с лучшего источника, тонкая настройка спрятана в «Точнее».
import { ChevronDown } from "lucide-react";
import { Dialog, Popover } from "radix-ui";
import { useState, type ReactNode } from "react";
import { toast } from "sonner";
import { Link, useLocation, useSearch } from "wouter";
import { downloads } from "../../app/runtime";
import { Button } from "../../components/Button";
import { Chip } from "../../components/Chip";
import { Cover } from "../../components/Cover";
import { InventoryStrip, ReadStrip, scaleOf, toRanges } from "../../components/InventoryStrip";
import { Switch } from "../../components/Switch";
import { call } from "../../ipc/api";
import { useAuth, useDevices, useInventoryTitle, useOutputRoot } from "../../ipc/queries";
import { queryClient } from "../../app/runtime";
import type { ChapterInfo, Select, TitleState } from "../../ipc/types";
import { canonKey } from "../../lib/remote";
import { chapterSources, missing, visibleChapters } from "../../lib/chapters";
import { plural } from "../../lib/format";
import { useUi } from "../../state/ui";
import { More } from "./More";
import { useChapters, useTitleModel, type TitleModel } from "./model";
import { AutodlSwitch, DevicePicker, HERE, keysOf, SentList, useSend } from "./remote";

const byNumber = (a: ChapterInfo, b: ChapterInfo) => Number(a.number) - Number(b.number);

/** Поставить главы в очередь и открыть панель загрузок (как в v2). */
export function useEnqueue(m: TitleModel) {
  const root = useOutputRoot();
  const setUi = useUi((s) => s.set);
  return (sourceId: string, mangaId: string, chapters: ChapterInfo[], overwrite = false) => {
    const ok = chapters.filter((c) => !c.paid).sort(byNumber);
    if (ok.length === 0) return toast("Нечего скачивать");
    downloads.enqueue([
      { outputRoot: root, title: m.name, sourceId, mangaId, cover: m.cover || null, chapters: ok, adult: m.adultTitle || null, overwrite },
    ]);
    setUi({ downloads: true });
  };
}

export function Title() {
  const params = new URLSearchParams(useSearch());
  const m = useTitleModel(params.get("dir"), params.get("norm"), params.get("uid"));
  const from = params.get("from");
  const [more, setMore] = useState(params.get("more") === "1");

  if (!m.name) return <p className="px-9 pt-7 text-dim">Открываю тайтл…</p>;

  return (
    <div className="flex flex-col gap-7 px-9 pt-6 pb-9 mob:gap-5 mob:px-4 mob:pt-4">
      {from ? (
        <Link href={`/search?q=${encodeURIComponent(from)}`} className="self-start text-[14px] text-link">
          ← Поиск: «{from}»{m.sources.length > 0 && ` · ${plural(m.sources.length, ["сайт", "сайта", "сайтов"])}`}
        </Link>
      ) : (
        <button type="button" onClick={() => history.back()} className="cursor-pointer self-start text-[14px] text-link">
          ← Назад
        </button>
      )}
      {more ? (
        <>
          <Compact m={m} onClose={() => setMore(false)} />
          <More m={m} />
        </>
      ) : (
        <>
          <Hero m={m} />
          <Where m={m} />
          <button
            type="button"
            aria-expanded={false}
            onClick={() => setMore(true)}
            className="flex cursor-pointer items-center justify-between border-2 border-rule-soft px-5 py-4 text-left [@media(hover:hover)]:hover:border-fg"
          >
            <span className="flex items-baseline gap-3">
              <span className="font-display text-[20px]">Точнее</span>
              <span className="text-[13px] text-dim">источник, перевод, выбор глав</span>
            </span>
            <ChevronDown size={18} aria-hidden="true" />
          </button>
        </>
      )}
    </div>
  );
}

/** Шапка в режиме «Точнее» (макет TitleMore): герой сворачивается. */
function Compact({ m, onClose }: { m: TitleModel; onClose: () => void }) {
  const here = m.local?.chapters.length ?? 0;
  const total = m.best?.chapters_count;
  return (
    <header className="flex items-center gap-4">
      <Cover title={m.name} src={m.cover} label={0} className="w-16" />
      <div className="flex min-w-0 flex-1 flex-col gap-1">
        <h1 className="font-display m-0 truncate text-[30px] leading-none font-normal mob:text-[22px] mob:leading-tight mob:whitespace-normal">{m.name}</h1>
        <span className="num text-[12px] text-dim">
          {m.sources.length} источников{here > 0 && ` · на этом ПК ${here}${total ? ` из ${total}` : ""}`}
        </span>
        <LocalSources m={m} />
      </div>
      <Button aria-expanded onClick={onClose}>
        Точнее <ChevronDown size={14} aria-hidden="true" className="rotate-180" />
      </Button>
    </header>
  );
}

function Hero({ m }: { m: TitleModel }) {
  const best = m.best;
  const chapters = useChapters(best?.result.source_id, best?.result.manga_id);
  const all = visibleChapters(chapters.data ?? [], "auto");
  const [target, setTarget] = useState(HERE);
  const remote = useInventoryTitle(m.uid);
  // «Недостающее» — относительно выбранного устройства (его ключи из инвентаря).
  const theirKeys = new Set(remote.data?.find((e) => e.device_id === target)?.keys ?? []);
  const lack = (target === HERE ? missing(all, m.localKeys) : all.filter((c) => !theirKeys.has(canonKey(c)))).filter((c) => !c.paid);
  const enqueue = useEnqueue(m);
  const send = useSend(m);
  const go = (chapters: ChapterInfo[], select: Select) => {
    if (!best) return;
    const { source_id, manga_id } = best.result;
    if (target === HERE) enqueue(source_id, manga_id, chapters);
    else void send(target, source_id, manga_id, select);
  };
  const d = m.details;
  const alt = [...new Set(m.title?.matches.flatMap((x) => x.result.alt_titles) ?? [])].filter((a) => a !== m.name);
  const searching = m.agg.isPending || (!!m.agg.data && !m.title);


  return (
    <section className="rise grid grid-cols-[250px_minmax(0,1fr)] gap-9 mob:grid-cols-1 mob:gap-5">
      <Cover title={m.name} src={m.cover} label={34} className="w-[250px] shadow-[8px_8px_0_var(--accent-2)] mob:w-[160px]" />
      <div className="flex min-w-0 flex-col gap-3.5">
        <div className="flex flex-wrap gap-2">
          {d?.genres.map((g) => <Chip key={g}>{g}</Chip>)}
          {d?.status && <Chip>{d.status}</Chip>}
          {d?.author && <Chip>{d.author}</Chip>}
          {m.adultTitle && <Chip tone="adult">18+</Chip>}
        </div>
        <h1 className="font-display m-0 text-[56px] leading-[1.02] font-normal mob:text-[32px]">{m.name}</h1>
        {alt.length > 0 && <span className="text-[15px] text-fg-2">{alt.join(" · ")}</span>}
        {d?.description && <p className="m-0 max-w-[62ch] text-[15px] text-fg-2">{d.description}</p>}

        <div className="mt-2 flex flex-wrap items-start gap-2.5">
          <Button
            variant="primary"
            disabled={!best || all.length === 0}
            sub={best ? `лучший источник: ${sourceName(best.result.source_id)}` : searching ? "ищу источники…" : "источник не найден"}
            onClick={() => go(all, { kind: "all" })}
          >
            Скачать всё{all.length > 0 && ` · ${all.length} гл.`}
          </Button>
          <Button disabled={!best || lack.length === 0} onClick={() => go(lack, keysOf(lack))}>
            Недостающее · {lack.length} гл.
          </Button>
          <FromChapter
            disabled={!best || all.length === 0}
            onPick={(n) => go(all.filter((c) => Number(c.number) >= n), { kind: "from", chapter: String(n) })}
          />
          <DevicePicker m={m} value={target} onChange={setTarget} />
        </div>
        <Reading m={m} />
      </div>
    </section>
  );
}

/** «С главы…»: поповер с номером главы. */
function FromChapter({ disabled, onPick }: { disabled: boolean; onPick: (n: number) => void }) {
  const [n, setN] = useState("");
  const [open, setOpen] = useState(false);
  return (
    <Popover.Root open={open} onOpenChange={setOpen}>
      <Popover.Trigger asChild>
        <Button disabled={disabled}>С главы…</Button>
      </Popover.Trigger>
      <Popover.Portal>
        <Popover.Content sideOffset={6} align="start" className="z-50 border-2 border-rule bg-panel p-3 shadow-[4px_4px_0_var(--accent)]">
          <form
            className="flex items-center gap-2"
            onSubmit={(e) => {
              e.preventDefault();
              const v = Number(n);
              if (Number.isFinite(v) && v > 0) {
                setOpen(false);
                onPick(v);
              }
            }}
          >
            <label className="num text-[13px] text-dim" htmlFor="from-ch">
              гл.
            </label>
            <input
              id="from-ch"
              autoFocus
              inputMode="numeric"
              value={n}
              onChange={(e) => setN(e.target.value)}
              className="num w-24 border-2 border-rule-soft bg-bg-deep px-2 py-1.5 text-fg"
            />
            <Button type="submit" variant="primary" size="sm">
              Скачать
            </Button>
          </form>
        </Popover.Content>
      </Popover.Portal>
    </Popover.Root>
  );
}

export function sourceName(id: string): string {
  const s = queryClient.getQueryData<{ sources: { id: string; name: string }[] }>(["bootstrap"])?.sources;
  return s?.find((x) => x.id === id)?.name ?? id;
}

function Reading({ m }: { m: TitleModel }) {
  const root = useOutputRoot();
  if (m.account) return <NoDirReading m={m} />;
  if (!m.local || !m.dir) return null;
  const st = m.local.state;
  const p = st.progress;
  const ch = p ? m.local.chapters.find((c) => c.key === p.chapter) : m.local.chapters[0];
  const tracked = st.tracked?.value ?? false;
  const setTracked = async (value: boolean) => {
    const state: TitleState = await call("state_patch", {
      outputRoot: root,
      dir: m.dir!,
      patch: { tracked: { value, updated_at: Math.floor(Date.now() / 1000) } },
    });
    queryClient.setQueryData(["library", root, "title", m.dir], { ...m.local!, state });
  };
  const href = ch ? `/read?dir=${encodeURIComponent(m.dir)}&ch=${encodeURIComponent(ch.dir)}&p=${p?.page ?? 0}` : null;
  return (
    <div className="mt-1 flex flex-wrap items-center gap-6">
      {href && (
        <Link href={href} className="text-[15px] font-semibold text-link">
          ▶ {p ? `Продолжить: гл. ${ch?.number}, стр. ${p.page + 1}` : "Читать с начала"}
        </Link>
      )}
      <Switch checked={tracked} onChange={(v) => void setTracked(v)} label="Отслеживать новые главы" />
      {tracked && <AutodlSwitch m={m} />}
      <DeleteTitle m={m} />
    </div>
  );
}

/**
 * Диалог-подтверждение опасного действия: кнопка-триггер, заголовок, текст и
 * «Отмена»/действие. `run` бросает — тост с ошибкой, диалог остаётся открытым.
 */
function Confirm(props: {
  trigger: string;
  title: ReactNode;
  children: ReactNode;
  action: string;
  busyText: string;
  run: () => Promise<void>;
  onOpenChange?: (open: boolean) => void;
}) {
  const [open, setOpen] = useState(false);
  const [busy, setBusy] = useState(false);
  const toggle = (v: boolean) => {
    setOpen(v);
    props.onOpenChange?.(v);
  };
  const go = async () => {
    setBusy(true);
    try {
      await props.run();
      setOpen(false);
    } catch (e) {
      toast.error(String(e)); // в т.ч. «Тайтл сейчас скачивается…»
    } finally {
      setBusy(false);
    }
  };
  return (
    <Dialog.Root open={open} onOpenChange={toggle}>
      <Dialog.Trigger asChild>
        <Button variant="danger" size="sm" className="ml-auto mob:ml-0">
          {props.trigger}
        </Button>
      </Dialog.Trigger>
      <Dialog.Portal>
        <Dialog.Overlay className="fixed inset-0 z-40 bg-black/55" />
        <Dialog.Content className="fixed top-1/3 left-1/2 z-50 flex w-[440px] -translate-x-1/2 flex-col gap-4 border-2 border-rule bg-panel p-6 shadow-[6px_6px_0_var(--crit)] mob:w-[calc(100%-32px)]">
          <Dialog.Title className="font-display m-0 text-[22px] font-normal">{props.title}</Dialog.Title>
          {props.children}
          <div className="flex justify-end gap-2.5">
            <Dialog.Close asChild>
              <Button>Отмена</Button>
            </Dialog.Close>
            <Button variant="danger" disabled={busy} onClick={() => void go()}>
              {busy ? props.busyText : props.action}
            </Button>
          </div>
        </Dialog.Content>
      </Dialog.Portal>
    </Dialog.Root>
  );
}

/** «Убрать из Моё» — tombstones тайтла в аккаунте; синк разнесёт по устройствам. */
async function forgetTitle(uid: string) {
  await call("title_forget", { uid });
  queryClient.removeQueries({ queryKey: ["uid-state", uid] });
  for (const k of ["library", "s4", "history"]) void queryClient.invalidateQueries({ queryKey: [k] });
}

const FORGET_NOTE = "Прогресс и закладки удалятся на всех устройствах.";

/**
 * «Удалить с этого ПК…» (D65 п.3): папка тайтла с диска. После входа прогресс
 * и закладки живут в аккаунте и остаются — или, с галочкой, уходят и они:
 * тайтл пропадает из «Моё». Без входа состояние в state.json папки.
 */
function DeleteTitle({ m }: { m: TitleModel }) {
  const root = useOutputRoot();
  const signedIn = useAuth().data?.signed_in ?? false;
  const [, navigate] = useLocation();
  const [forget, setForget] = useState(false);
  const canForget = signedIn && !!m.uid;
  const chapters = m.local?.chapters ?? [];
  const mb = Math.round(chapters.reduce((s, c) => s + c.bytes, 0) / 1_048_576);
  const run = async () => {
    await call("library_delete_title", { outputRoot: root, dir: m.dir! });
    for (const k of ["library", "s4"]) void queryClient.invalidateQueries({ queryKey: [k] });
    let msg = `«${m.name}» удалён с этого ПК`;
    if (forget && canForget) {
      try {
        await forgetTitle(m.uid!);
        msg += " и из «Моё»";
      } catch (e) {
        toast.error(`Папка удалена, но убрать из «Моё» не вышло: ${String(e)}`);
      }
    }
    toast(msg);
    navigate("/mine");
  };
  const note = !signedIn
    ? "Без входа прогресс и закладки хранятся в папке тайтла — они удалятся вместе с ней."
    : forget
      ? FORGET_NOTE
      : "Прогресс и закладки останутся в аккаунте.";
  return (
    <Confirm
      trigger="Удалить с этого ПК…"
      title={
        <>
          Удалить {plural(chapters.length, ["главу", "главы", "глав"])}
          {mb > 0 && ` (~${mb} МБ)`} с диска?
        </>
      }
      action="Удалить"
      busyText="Удаляю…"
      run={run}
      onOpenChange={(v) => v && setForget(false)}
    >
      <Dialog.Description className="m-0 text-fg-2">
        «{m.name}» пропадёт с этого ПК{forget && canForget ? " и из «Моё»" : ""}. {note}
      </Dialog.Description>
      {canForget && (
        <label className="flex cursor-pointer items-start gap-2.5 text-[14px]">
          <input type="checkbox" checked={forget} onChange={(e) => setForget(e.target.checked)} className="mt-0.5 h-4 w-4 accent-[var(--crit)]" />
          <span>Убрать и из «Моё» — прогресс и закладки удалятся на всех устройствах</span>
        </label>
      )}
    </Confirm>
  );
}

/** «Убрать из Моё» для тайтла без папки на этом ПК (только из аккаунта). */
function ForgetTitle({ m }: { m: TitleModel }) {
  const [, navigate] = useLocation();
  const run = async () => {
    await forgetTitle(m.account!.uid);
    toast(`«${m.name}» убран из «Моё»`);
    navigate("/mine");
  };
  return (
    <Confirm trigger="Убрать из «Моё»…" title={`Убрать «${m.name}» из «Моё»?`} action="Убрать" busyText="Убираю…" run={run}>
      <Dialog.Description className="m-0 text-fg-2">
        {FORGET_NOTE} Отслеживание снимется. Главы, скачанные на других устройствах, останутся на их дисках.
      </Dialog.Description>
    </Confirm>
  );
}

/** «MangaLib: 113 · Senkuro: 11» — с каких источников главы на этом ПК (D65 п.7). */
function LocalSources({ m }: { m: TitleModel }) {
  const by = chapterSources(m.local?.chapters ?? [], m.local?.meta?.chapter_sources ?? {});
  if (by.length < 2) return null;
  return (
    <span className="num text-[12px] text-fg-2" aria-label="Источники глав на этом ПК">
      {by.map(([id, n]) => `${id ? sourceName(id) : "неизвестно"}: ${n}`).join(" · ")}
    </span>
  );
}

const chapterOf = (key: string) => key.slice(key.indexOf("-") + 1);

/**
 * Тайтл без папки на этом ПК (S1, D60): где остановился и закладки — с других
 * устройств; читалки нет, пока главы не скачаны. «Отслеживать» — по uid.
 */
function NoDirReading({ m }: { m: TitleModel }) {
  const a = m.account!;
  const st = a.state;
  const p = st.progress;
  const marks = Object.entries(st.bookmarks);
  const tracked = st.tracked?.value ?? false;
  const setTracked = async (value: boolean) => {
    try {
      const state = await call("state_patch_uid", { uid: a.uid, patch: { tracked: { value, updated_at: Math.floor(Date.now() / 1000) } } });
      queryClient.setQueryData(["uid-state", a.uid], { ...a, state });
      void queryClient.invalidateQueries({ queryKey: ["library"] });
    } catch (e) {
      toast.error(String(e));
    }
  };
  const unmark = async (key: string) => {
    try {
      const state = await call("remove_bookmark_uid", { uid: a.uid, key });
      queryClient.setQueryData(["uid-state", a.uid], { ...a, state });
    } catch (e) {
      toast.error(String(e));
    }
  };
  return (
    <div className="mt-1 flex flex-col gap-2">
      <div className="flex flex-wrap items-center gap-6">
        <span className="text-[15px] text-fg-2">
          {p ? `Остановились: гл. ${chapterOf(p.chapter)}, стр. ${p.page + 1}` : "Ещё не читали"}
          <span className="text-dim"> · на этом ПК глав нет — скачайте, чтобы читать</span>
        </span>
        <Switch checked={tracked} onChange={(v) => void setTracked(v)} label="Отслеживать новые главы" />
        {tracked && <AutodlSwitch m={m} />}
        <ForgetTitle m={m} />
      </div>
      {marks.length > 0 && (
        <ul aria-label="Закладки" className="m-0 flex list-none flex-wrap gap-2 p-0">
          {marks.slice(0, 6).map(([key, b]) => (
            <li key={key} className="flex items-center">
              <Chip>
                гл. {chapterOf(b.chapter)}, стр. {b.page + 1}
                {b.note && ` · ${b.note}`}
              </Chip>
              <button
                type="button"
                aria-label={`Удалить закладку: гл. ${chapterOf(b.chapter)}, стр. ${b.page + 1}`}
                onClick={() => void unmark(key)}
                className="cursor-pointer px-1.5 text-dim [@media(hover:hover)]:hover:text-fg"
              >
                ×
              </button>
            </li>
          ))}
        </ul>
      )}
    </div>
  );
}

function Where({ m }: { m: TitleModel }) {
  const inv = useInventoryTitle(m.uid);
  const devices = useDevices();
  const here = toRanges((m.local?.chapters ?? []).map((c) => Number(c.number)));
  const others = (inv.data ?? []).filter((e) => !e.this_device && e.count > 0);
  if (here.length === 0 && others.length === 0) return <SentList uid={m.uid} />;
  const scale = scaleOf([here, ...others.map((e) => e.segments)], m.best?.chapters_count ?? 0);
  const p = (m.local?.state ?? m.account?.state)?.progress;
  const readTo = p && Number.isFinite(Number(chapterOf(p.chapter))) ? chapterOf(p.chapter) : null;
  return (
    <section className="rise flex flex-col gap-3 border-2 border-rule p-4" style={{ ["--i" as string]: 1 }}>
      <div className="flex items-baseline justify-between">
        <h2 className="font-display m-0 text-[20px] font-normal">Где лежит</h2>
        <span className="num text-[12px] text-dim">
          шкала: гл. {scale.lo} → {scale.hi}
        </span>
      </div>
      {here.length > 0 && <InventoryStrip device="Этот ПК" ranges={here} scale={scale} thisDevice />}
      <LocalSources m={m} />
      {others.map((e) => (
        <InventoryStrip key={e.device_id} device={devices.data?.find((d) => d.id === e.device_id)?.name ?? "Устройство"} ranges={e.segments} scale={scale} thisDevice={false} />
      ))}
      {readTo && <ReadStrip chapter={readTo} scale={scale} />}
      <SentList uid={m.uid} />
    </section>
  );
}
