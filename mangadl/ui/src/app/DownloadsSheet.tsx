// Выдвижная панель загрузок (UI-SPEC § 5, макет Downloads): «Сейчас» с
// розовым оттиском, очередь с перетаскиванием (D18: в памяти), «Готово за
// сессию» итогами чипами. «Пауза» — после текущей главы (Q-S2-7).
import { GripVertical, X } from "lucide-react";
import { Reorder, useDragControls } from "motion/react";
import { Dialog } from "radix-ui";
import { Bar } from "../components/Bar";
import { Button } from "../components/Button";
import { Chip } from "../components/Chip";
import { Cover } from "../components/Cover";
import { useBootstrap, usePhone } from "../ipc/queries";
import type { DownloadReport } from "../ipc/types";
import { range } from "../lib/format";
import { useDownloadsState, type Job, type Task } from "../state/downloads";
import { useUi } from "../state/ui";
import { downloads } from "./runtime";

/** Кнопки панели на телефоне: тач-цель 44 px без ПК-полей. */
const TAP = "mob:min-h-11 mob:px-3.5 mob:text-[13px]";

const nums = (t: Task) => t.chapters.map((c) => Number(c.number)).filter(Number.isFinite);
const chaptersLabel = (t: Task) => {
  const n = nums(t);
  return n.length ? `гл. ${range(Math.min(...n), Math.max(...n))}` : `${t.chapters.length} гл.`;
};

export function DownloadsSheet() {
  const open = useUi((s) => s.downloads);
  const set = useUi((s) => s.set);
  const { job, queue, history, paused } = useDownloadsState(downloads, (s) => s);
  const boot = useBootstrap();
  const phone = usePhone();
  const site = (id: string) => boot.data?.sources.find((s) => s.id === id)?.name ?? id;

  return (
    <Dialog.Root open={open} onOpenChange={(downloads) => set({ downloads })}>
      <Dialog.Portal>
        <Dialog.Overlay className="fixed inset-0 z-40 bg-black/75" />
        {/* Телефон: на весь экран без левой рамки и оттиска (на 360 px они давали
            белую полосу только слева), поля симметричные, с учётом статус-бара и жестов. */}
        <Dialog.Content className="fixed top-0 right-0 z-50 flex h-full w-[460px] max-w-full flex-col gap-6 overflow-y-auto border-l-2 border-rule bg-bg p-6 shadow-[-8px_0_0_var(--accent)] mob:w-full mob:gap-4 mob:border-l-0 mob:px-4 mob:pt-0 mob:pb-[calc(var(--safe-b)+16px)] mob:shadow-none">
          <div className="-mx-6 -mt-6 flex items-center gap-3 border-b-2 border-rule px-6 py-4 mob:sticky mob:top-0 mob:z-10 mob:-mx-4 mob:mt-0 mob:gap-2 mob:bg-bg mob:px-4 mob:pt-[calc(var(--safe-t)+8px)] mob:pb-2">
            <Dialog.Title className="font-display m-0 mr-auto text-[28px] font-normal mob:text-[22px]">Загрузки</Dialog.Title>
            <Button size="sm" className={TAP} aria-pressed={paused} onClick={() => downloads.setPaused(!paused)} title="Текущая глава докачается, следующая не начнётся">
              {paused ? "Продолжить" : "Пауза"}
            </Button>
            <Dialog.Close aria-label="Закрыть" className="flex cursor-pointer items-center justify-center border-2 border-rule-soft p-1.5 mob:h-11 mob:w-11">
              <X size={18} aria-hidden="true" />
            </Dialog.Close>
          </div>
          <Dialog.Description className="sr-only">Текущая скачка, очередь и итоги за сессию</Dialog.Description>

          <Current job={job} site={site} paused={paused} />

          {queue.length > 0 && (
            <section className="flex flex-col gap-2" aria-labelledby="q-h">
              <div className="flex items-baseline justify-between gap-3">
                <h3 id="q-h" className="eyebrow m-0">
                  Очередь · {queue.length}
                </h3>
                <span className="text-right text-[11px] text-dim">{phone ? "тяни за ⋮⋮, чтобы поменять порядок" : "перетащи, чтобы поменять порядок"}</span>
              </div>
              <Reorder.Group axis="y" values={queue} onReorder={(q: Task[]) => downloads.reorder(q)} className="m-0 flex list-none flex-col gap-1.5 p-0">
                {queue.map((t) => (
                  <QueueItem key={t.id} t={t} site={site} phone={phone} />
                ))}
              </Reorder.Group>
            </section>
          )}

          {history.length > 0 && (
            <section className="flex flex-col gap-2" aria-labelledby="h-h">
              <h3 id="h-h" className="eyebrow m-0">
                Готово за сессию
              </h3>
              <ul className="m-0 flex list-none flex-col p-0">
                {history.map((j) => (
                  <Done key={j.id} j={j} sep={phone ? "/" : "\\"} />
                ))}
              </ul>
            </section>
          )}

          {!job && queue.length === 0 && history.length === 0 && <p className="text-dim">Сейчас ничего не качается.</p>}
          <p className="mt-auto text-[12px] text-dim">Очередь переживает перезапуск только как «докачать недостающее» — повтор дешёвый, скачанное пропускается.</p>
        </Dialog.Content>
      </Dialog.Portal>
    </Dialog.Root>
  );
}

/** Строка очереди. Телефон: тащить только за ручку — иначе палец, листающий
 * панель, хватал строку и менял порядок вместо прокрутки. */
function QueueItem({ t, site, phone }: { t: Task; site: (id: string) => string; phone: boolean }) {
  const drag = useDragControls();
  return (
    <Reorder.Item value={t} dragListener={!phone} dragControls={drag} className="flex cursor-grab items-center gap-2.5 border-b border-rule-soft bg-bg py-2 active:cursor-grabbing mob:gap-2 mob:py-1">
      <span aria-hidden="true" onPointerDown={(e) => drag.start(e)} className="flex shrink-0 items-center justify-center text-dim [touch-action:none] mob:h-11 mob:w-7">
        <GripVertical size={16} />
      </span>
      <Cover title={t.title} src={t.cover} label={0} thin className="w-8" />
      <span className="flex min-w-0 flex-1 flex-col">
        <b className="truncate text-[14px]">{t.title}</b>
        <span className="num truncate text-[11px] text-dim">
          {t.origin?.startsWith("с ") ? <span className="text-link">{t.origin}</span> : site(t.sourceId)} · {chaptersLabel(t)}
        </span>
      </span>
      <button type="button" aria-label={`Убрать «${t.title}» из очереди`} className="flex shrink-0 cursor-pointer items-center justify-center p-1 text-dim mob:h-11 mob:w-11" onClick={() => downloads.remove(t.id)}>
        <X size={16} aria-hidden="true" />
      </button>
    </Reorder.Item>
  );
}

function Current({ job, site, paused }: { job: Job | null; site: (id: string) => string; paused: boolean }) {
  if (!job) return paused ? <p className="m-0 text-warn">Пауза: очередь ждёт.</p> : null;
  const p = job.progress;
  const ch = p ? job.chapters[Math.min(p.chapters_done, job.chapters.length - 1)]?.number : undefined;
  return (
    <section className="flex flex-col gap-3 border-2 border-rule bg-panel p-4 shadow-[6px_6px_0_var(--accent-2)] mob:p-3 mob:shadow-[4px_4px_0_var(--accent-2)]" aria-labelledby="now-h">
      <span id="now-h" className="eyebrow">
        Сейчас
      </span>
      <div className="flex items-start gap-3">
        <Cover title={job.title} src={job.cover} label={0} thin className="w-10" />
        <span className="flex min-w-0 flex-1 flex-col">
          <b className="text-[16px] [overflow-wrap:anywhere] mob:text-[15px]">{job.title}</b>
          <span className="num text-[12px] text-fg-2">
            {site(job.sourceId)}
            {ch && ` · гл. ${ch}`}
            {p && p.pages_total > 0 && ` · стр. ${p.pages_done} / ${p.pages_total}`}
          </span>
        </span>
        <Button size="sm" className={TAP} onClick={() => void downloads.cancelCurrent()}>
          Отменить
        </Button>
      </div>
      <Bar value={p && p.pages_total ? p.pages_done / p.pages_total : 0} label="Страницы текущей главы" />
      <span className="num text-[12px] text-dim">
        {p ? `глава ${p.chapters_done + 1} из ${p.chapters_total}` : "Начинаю…"}
        {paused && <span className="text-warn"> · пауза после этой главы</span>}
      </span>
    </section>
  );
}

/** Итог задания чипами (нули скрыты, как в v2) + откуда и когда. */
function Done({ j, sep }: { j: Job; sep: string }) {
  const r: DownloadReport | null = j.report;
  const chips: [number, string, "ok" | "lock" | "plain"][] = r
    ? [
        [r.chapters_done, "готово", "ok"],
        [r.chapters_skipped, "пропущено", "plain"],
        [r.chapters_locked, "платных", "lock"],
        [r.chapters_unreleased, "не вышло", "plain"],
        [r.chapters_failed, "ошибок", "lock"],
      ]
    : [];
  return (
    <li className="grid grid-cols-[32px_minmax(0,1fr)] gap-x-3 gap-y-1.5 border-b border-rule-soft py-2.5 [&>*:not(:first-child)]:col-start-2">
      <Cover title={j.title} src={j.cover} label={0} thin className="row-span-4 w-8" />
      <span className="text-[14px]">
        <b>{j.title}</b> <span className="num text-[12px] text-dim">· {chaptersLabel(j)}</span>
      </span>
      <span className="flex flex-wrap items-center gap-1.5">
        {j.status === "error" ? (
          <Chip tone="lock">ошибка: {j.error}</Chip>
        ) : (
          <>
            {r?.cancelled && <Chip tone="lock">остановлено</Chip>}
            {r?.paused && <Chip tone="plain">пауза · {r.chapters_remaining} гл. в очереди</Chip>}
            {chips.filter(([n]) => n > 0).map(([n, label, tone]) => (
              <Chip key={label} tone={tone}>
                {label} {n}
              </Chip>
            ))}
          </>
        )}
        {j.origin && <span className="num text-[11px] text-dim">{j.origin}</span>}
      </span>
      {r?.output_dir && (
        <span className="num truncate text-[11px] text-dim" title={`${j.outputRoot}${sep}${r.output_dir}`}>
          Папка: {j.outputRoot}
          {sep}
          {r.output_dir}
        </span>
      )}
      {r && r.errors.length > 0 && (
        <details className="text-[12px] text-dim">
          <summary className="cursor-pointer">Подробности ({r.errors.length})</summary>
          <ul className="m-0 pl-5">
            {r.errors.map((e) => (
              <li key={e}>{e}</li>
            ))}
          </ul>
        </details>
      )}
    </li>
  );
}
