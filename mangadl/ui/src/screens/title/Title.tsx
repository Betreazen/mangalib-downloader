// Тайтл (UI-SPEC § 5, D29; макеты Title/TitleMore): главная кнопка «Скачать
// всё» с лучшего источника, тонкая настройка спрятана в «Точнее».
import { ChevronDown, Play } from "lucide-react";
import { Dialog } from "radix-ui";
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
import { useAuth, useDevices, useHere, useInventoryTitle, useOutputRoot } from "../../ipc/queries";
import { queryClient } from "../../app/runtime";
import type { ChapterInfo, Select, TitleState } from "../../ipc/types";
import { canonKey } from "../../lib/remote";
import { chapterSources, missing, visibleChapters } from "../../lib/chapters";
import { plural } from "../../lib/format";
import { chapterOfKey, readTarget } from "../../lib/reading";
import { onDevice } from "../../lib/remote";
import { useUi } from "../../state/ui";
import { FromChapter, MoreMenu } from "./actions";
import { More } from "./More";
import { useChapters, useTitleModel, type TitleModel } from "./model";
import { AutodlSwitch, DevicePicker, HERE, keysOf, SentList, useOtherDevices, useSend } from "./remote";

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
            className="flex cursor-pointer items-center justify-between border-2 border-rule-soft px-5 py-4 text-left mob:px-4 mob:py-3 [@media(hover:hover)]:hover:border-fg"
          >
            <span className="flex items-baseline gap-3 mob:flex-col mob:gap-0.5">
              <span className="font-display text-[20px] mob:text-[18px]">Точнее</span>
              <span className="text-[13px] text-dim mob:text-[12px]">источник, перевод, выбор глав</span>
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
  const n = m.local?.chapters.length ?? 0;
  const here = useHere();
  const total = m.best?.chapters_count;
  return (
    <header className="flex items-center gap-4 mob:gap-3">
      <Cover title={m.name} src={m.cover} label={0} className="w-16 mob:w-12" />
      <div className="flex min-w-0 flex-1 flex-col gap-1">
        <h1 className="font-display m-0 truncate text-[30px] leading-none font-normal mob:text-[20px] mob:leading-tight mob:whitespace-normal">{m.name}</h1>
        <span className="num text-[12px] text-dim">
          {m.sources.length} источников{n > 0 && ` · ${here.at} ${n}${total ? ` из ${total}` : ""}`}
        </span>
        <LocalSources m={m} />
      </div>
      <Button aria-expanded onClick={onClose} className="mob:px-3 mob:py-2">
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
  const others = useOtherDevices();
  const [, navigate] = useLocation();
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
  const fromChapter = (n: number) => go(all.filter((c) => Number(c.number) >= n), { kind: "from", chapter: String(n) });
  const d = m.details;
  const alt = [...new Set(m.title?.matches.flatMap((x) => x.result.alt_titles) ?? [])].filter((a) => a !== m.name);
  const searching = m.agg.isPending || (!!m.agg.data && !m.title);
  const srcText = best ? `лучший источник: ${sourceName(best.result.source_id)}` : searching ? "ищу источники…" : "источник не найден";
  // Читать можно скачанное здесь; прогресс — из аккаунта (мог прийти с другого устройства).
  const read = m.local && m.dir ? readTarget(m.dir, m.local) : null;
  const progress = (m.local?.state ?? m.account?.state)?.progress;
  const from = progress ? chapterOfKey(progress.chapter) : undefined;
  const noDl = !best || all.length === 0;
  const picker = m.uid && others.length > 0 ? <DevicePicker m={m} value={target} onChange={setTarget} /> : null;
  const there = target === HERE ? null : onDevice(others.find((x) => x.id === target));

  return (
    <section className="rise grid grid-cols-[250px_minmax(0,1fr)] gap-9 mob:flex mob:flex-col mob:gap-4">
      <Cover title={m.name} src={m.cover} label={34} className="w-[250px] shadow-[8px_8px_0_var(--accent-2)] mob:hidden" />
      <div className="flex min-w-0 flex-col gap-3.5 mob:gap-3">
        {/* На телефоне обложка сжимается и встаёт рядом с названием — меньше прокрутки. */}
        <div className="flex items-end gap-4">
          <Cover title={m.name} src={m.cover} label={16} className="hidden w-[104px] shadow-[5px_5px_0_var(--accent-2)] mob:block" />
          <div className="flex min-w-0 flex-col gap-3.5 mob:gap-2">
            <div className="flex flex-wrap gap-2 mob:gap-1.5">
              {d?.genres.map((g) => <Chip key={g}>{g}</Chip>)}
              {d?.status && <Chip>{d.status}</Chip>}
              {d?.author && <Chip>{d.author}</Chip>}
              {m.adultTitle && <Chip tone="adult">18+</Chip>}
            </div>
            <h1 className="font-display m-0 text-[56px] leading-[1.02] font-normal [overflow-wrap:anywhere] mob:text-[26px] mob:leading-[1.08]">{m.name}</h1>
            {alt.length > 0 && <span className="text-[15px] text-fg-2 mob:text-[13px]">{alt.join(" · ")}</span>}
          </div>
        </div>
        {d?.description && <p className="m-0 max-w-[62ch] text-[15px] text-fg-2 mob:text-[14px]">{d.description}</p>}

        {/* Ряд ПК: всё на виду. Телефон: «Читать» крупно, «Скачать всё» и «⋯». */}
        <div className="mt-2 flex flex-wrap items-start gap-2.5 mob:mt-1 mob:grid mob:grid-cols-[minmax(0,1fr)_auto] mob:gap-2">
          {read && (
            <Button variant="primary" className="mob:col-span-2 mob:h-12 mob:min-w-0 mob:py-0" onClick={() => navigate(read.href)}>
              <Play size={15} aria-hidden="true" fill="currentColor" className="shrink-0" />
              <span className="truncate">{read.label}</span>
            </Button>
          )}
          <Button
            variant={read ? "secondary" : "primary"}
            disabled={noDl}
            sub={srcText}
            subClassName="mob:hidden"
            className="mob:h-11 mob:min-w-0 mob:py-0"
            onClick={() => go(all, { kind: "all" })}
          >
            <span className="truncate">Скачать всё{all.length > 0 && ` · ${all.length} гл.`}</span>
          </Button>
          <div className="contents mob:hidden">
            <Button disabled={!best || lack.length === 0} onClick={() => go(lack, keysOf(lack))}>
              Недостающее · {lack.length} гл.
            </Button>
            <FromChapter disabled={noDl} initial={from} onPick={fromChapter} />
            {picker}
          </div>
          <MoreMenu
            className="!hidden mob:!inline-flex mob:h-11"
            disabled={noDl}
            lack={best ? lack.length : 0}
            onLack={() => go(lack, keysOf(lack))}
            from={from}
            onFrom={fromChapter}
            picker={picker}
          />
          <span className="num hidden text-[12px] text-dim mob:col-span-2 mob:block">
            {srcText}
            {there && <span className="text-link"> · {there}</span>}
          </span>
        </div>
        {!read && <NoChaptersHint m={m} />}
        <Reading m={m} />
      </div>
    </section>
  );
}

/** Глав на этом устройстве нет: где остановились (с другого устройства) и что сделать. */
function NoChaptersHint({ m }: { m: TitleModel }) {
  const here = useHere();
  const p = (m.local?.state ?? m.account?.state)?.progress;
  if (!m.local && !m.account) return null;
  return (
    <p className="m-0 text-[14px] text-fg-2">
      {p ? `Остановились: гл. ${chapterOfKey(p.chapter)}, стр. ${p.page + 1}` : "Ещё не читали"}
      <span className="text-dim">
        {" "}
        · {here.at} глав нет — скачайте, чтобы читать
      </span>
    </p>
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
  const tracked = st.tracked?.value ?? false;
  const setTracked = async (value: boolean) => {
    const state: TitleState = await call("state_patch", {
      outputRoot: root,
      dir: m.dir!,
      patch: { tracked: { value, updated_at: Math.floor(Date.now() / 1000) } },
    });
    queryClient.setQueryData(["library", root, "title", m.dir], { ...m.local!, state });
  };
  return (
    <div className="mt-1 flex flex-wrap items-center gap-6 mob:mt-0 mob:gap-x-4 mob:gap-y-3">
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
 * «Удалить с этого ПК/телефона…» (D65 п.3): папка тайтла с диска. После входа прогресс
 * и закладки живут в аккаунте и остаются — или, с галочкой, уходят и они:
 * тайтл пропадает из «Моё». Без входа состояние в state.json папки.
 */
function DeleteTitle({ m }: { m: TitleModel }) {
  const root = useOutputRoot();
  const signedIn = useAuth().data?.signed_in ?? false;
  const [, navigate] = useLocation();
  const [forget, setForget] = useState(false);
  const here = useHere();
  const canForget = signedIn && !!m.uid;
  const chapters = m.local?.chapters ?? [];
  const mb = Math.round(chapters.reduce((s, c) => s + c.bytes, 0) / 1_048_576);
  const run = async () => {
    await call("library_delete_title", { outputRoot: root, dir: m.dir! });
    for (const k of ["library", "s4"]) void queryClient.invalidateQueries({ queryKey: [k] });
    let msg = `«${m.name}» удалён ${here.from}`;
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
      trigger={`Удалить ${here.from}…`}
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
        «{m.name}» пропадёт {here.from}{forget && canForget ? " и из «Моё»" : ""}. {note}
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

const chapterOf = chapterOfKey;

/**
 * Тайтл без папки на этом ПК (S1, D60): где остановился и закладки — с других
 * устройств; читалки нет, пока главы не скачаны. «Отслеживать» — по uid.
 */
function NoDirReading({ m }: { m: TitleModel }) {
  const a = m.account!;
  const st = a.state;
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
    <div className="mt-1 flex flex-col gap-2 mob:mt-0">
      <div className="flex flex-wrap items-center gap-6 mob:gap-x-4 mob:gap-y-3">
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
  const self = useHere();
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
      {here.length > 0 && <InventoryStrip device={self.name} ranges={here} scale={scale} thisDevice />}
      <LocalSources m={m} />
      {others.map((e) => (
        <InventoryStrip key={e.device_id} device={devices.data?.find((d) => d.id === e.device_id)?.name ?? "Устройство"} ranges={e.segments} scale={scale} thisDevice={false} />
      ))}
      {readTo && <ReadStrip chapter={readTo} scale={scale} />}
      <SentList uid={m.uid} />
    </section>
  );
}
