// Выдвижная панель загрузок (UI-SPEC § 5). На этапе A — каркас: текущая
// задача, очередь, отмена. Перестановка, итоги и вид по макету — этап E.
import { Dialog } from "radix-ui";
import { X } from "lucide-react";
import { Bar } from "../components/Bar";
import { Button } from "../components/Button";
import { useDownloadsState } from "../state/downloads";
import { useUi } from "../state/ui";
import { downloads } from "./runtime";

export function DownloadsSheet() {
  const open = useUi((s) => s.downloads);
  const set = useUi((s) => s.set);
  const { job, queue } = useDownloadsState(downloads, (s) => s);
  const p = job?.progress;

  return (
    <Dialog.Root open={open} onOpenChange={(downloads) => set({ downloads })}>
      <Dialog.Portal>
        <Dialog.Overlay className="fixed inset-0 z-40 bg-black/55" />
        <Dialog.Content className="fixed top-0 right-0 z-50 flex h-full w-[460px] max-w-full flex-col gap-6 border-l-2 border-rule bg-bg p-6 shadow-[-8px_0_0_var(--accent)]">
          <div className="flex items-center justify-between">
            <Dialog.Title className="font-display m-0 text-[28px] font-normal">Загрузки</Dialog.Title>
            <Dialog.Close aria-label="Закрыть" className="cursor-pointer border-2 border-rule-soft p-1.5">
              <X size={18} aria-hidden="true" />
            </Dialog.Close>
          </div>
          <Dialog.Description className="sr-only">Текущая скачка и очередь</Dialog.Description>
          {job ? (
            <section className="flex flex-col gap-3 border-2 border-rule bg-panel p-4 shadow-[6px_6px_0_var(--accent-2)]">
              <span className="eyebrow">Сейчас</span>
              <b className="text-[16px]">{job.title}</b>
              <span className="num text-[12px] text-fg-2">{p?.message ?? "Начинаю…"}</span>
              <Bar value={p && p.pages_total ? p.pages_done / p.pages_total : 0} label="Страницы главы" />
              {p && (
                <span className="num text-[12px] text-dim">
                  глава {p.chapters_done + 1} из {p.chapters_total} · стр. {p.pages_done} / {p.pages_total}
                </span>
              )}
              <Button variant="danger" size="sm" className="self-start" onClick={() => void downloads.cancelCurrent()}>
                Отменить
              </Button>
            </section>
          ) : (
            <p className="text-dim">Сейчас ничего не качается.</p>
          )}
          {queue.length > 0 && (
            <section className="flex flex-col">
              <span className="eyebrow mb-2">Очередь · {queue.length}</span>
              {queue.map((t) => (
                <div key={t.id} className="flex items-center gap-3 border-b border-rule-soft py-2">
                  <span className="min-w-0 flex-1 truncate">{t.title}</span>
                  <span className="num text-[11px] text-dim">{t.chapters.length} гл.</span>
                  <button
                    type="button"
                    aria-label={`Убрать «${t.title}» из очереди`}
                    className="cursor-pointer p-1 text-dim"
                    onClick={() => downloads.remove(t.id)}
                  >
                    <X size={16} aria-hidden="true" />
                  </button>
                </div>
              ))}
            </section>
          )}
        </Dialog.Content>
      </Dialog.Portal>
    </Dialog.Root>
  );
}
