// Палитра Ctrl K (UI-SPEC § 3): Тайтлы → Действия → Перейти → Недавние запросы.
import { Command } from "cmdk";
import { useState } from "react";
import { toast } from "sonner";
import { useLocation } from "wouter";
import { call } from "../ipc/api";
import { useHistory, useLibrary, useOutputRoot, usePatchSettings, useSettings } from "../ipc/queries";
import { useUi } from "../state/ui";

const GO: [string, string][] = [
  ["Главная", "/"],
  ["Поиск", "/search"],
  ["Моё", "/mine"],
  ["Топ-100", "/top"],
  ["Настройки", "/settings/account"],
];

const item =
  "flex cursor-pointer items-center justify-between gap-3 border-2 border-transparent px-3 py-2 text-[14px] data-[selected=true]:border-rule data-[selected=true]:bg-hover";
const group = "[&_[cmdk-group-heading]]:eyebrow [&_[cmdk-group-heading]]:px-3 [&_[cmdk-group-heading]]:pt-3 [&_[cmdk-group-heading]]:pb-1";

export function Palette() {
  const open = useUi((s) => s.palette);
  const set = useUi((s) => s.set);
  const [, navigate] = useLocation();
  const lib = useLibrary();
  const searches = useHistory<{ q: string }>("search");
  const root = useOutputRoot();
  const theme = useSettings().data?.theme ?? "dark";
  const patch = usePatchSettings();
  const [q, setQ] = useState("");

  const run = (fn: () => void) => () => {
    set({ palette: false });
    fn();
  };

  return (
    <Command.Dialog
      open={open}
      onOpenChange={(palette) => set({ palette })}
      label="Палитра команд"
      overlayClassName="fixed inset-0 z-40 bg-black/55"
      contentClassName="fixed top-[12vh] left-1/2 z-50 w-[640px] max-w-[92vw] -translate-x-1/2 border-2 border-rule bg-panel shadow-[8px_8px_0_var(--accent)]"
    >
      <Command.Input
        value={q}
        onValueChange={setQ}
        placeholder="Тайтл, действие или раздел…"
        className="w-full border-b-2 border-rule bg-bg-deep px-4 py-3.5 text-[16px] text-fg outline-none placeholder:text-dim"
      />
      <Command.List className="max-h-[56vh] overflow-y-auto p-2">
        <Command.Group heading="Тайтлы" className={group}>
          {(lib.data ?? []).map((t) => (
            <Command.Item key={t.dir} value={`тайтл ${t.title}`} className={item} onSelect={run(() => navigate(`/title?dir=${encodeURIComponent(t.dir)}`))}>
              {t.title}
              <span className="num text-[11px] text-dim">{t.chapters} гл.</span>
            </Command.Item>
          ))}
        </Command.Group>

        <Command.Group heading="Действия" className={group}>
          <Command.Item
            className={item}
            onSelect={run(() =>
              toast.promise(call("tracker_check_now", { outputRoot: root }), {
                loading: "Проверяю новые главы…",
                success: "Проверка закончена",
                error: (e) => String(e),
              }),
            )}
          >
            Проверить новые главы
          </Command.Item>
          <Command.Item className={item} onSelect={run(() => patch.mutate({ theme: theme === "dark" ? "light" : "dark" }))}>
            Тема: {theme === "dark" ? "«Бумага»" : "«Тушь»"}
          </Command.Item>
          <Command.Item className={item} onSelect={run(() => void call("sync_now"))}>
            Синхронизировать сейчас
          </Command.Item>
        </Command.Group>

        <Command.Group heading="Перейти" className={group}>
          {GO.map(([label, to]) => (
            <Command.Item key={to} value={`перейти ${label}`} className={item} onSelect={run(() => navigate(to))}>
              {label}
            </Command.Item>
          ))}
        </Command.Group>

        <Command.Group heading="Недавние запросы" className={group}>
          {(searches.data ?? []).slice(0, 6).map((h) => (
            <Command.Item key={h.key} value={`запрос ${h.value.q}`} className={item} onSelect={run(() => navigate(`/search?q=${encodeURIComponent(h.value.q)}`))}>
              {h.value.q}
            </Command.Item>
          ))}
        </Command.Group>
        {/* Последней группой: Enter сначала открывает своё (тайтл, действие), иначе ищет везде. */}
        <Command.Group forceMount className={group}>
          {q.trim() && (
              <Command.Item
                forceMount
                value="искать на всех сайтах"
                className={item}
                onSelect={run(() => navigate(`/search?q=${encodeURIComponent(q.trim())}`))}
              >
                Искать «{q.trim()}» на всех сайтах
                <kbd className="num text-[11px] text-dim">Enter</kbd>
              </Command.Item>
            )}
        </Command.Group>
      </Command.List>
      <div className="num flex gap-4 border-t-2 border-rule-soft px-4 py-2 text-[11px] text-dim">
        <span>↑↓ выбрать</span>
        <span>Enter открыть</span>
        <span>Esc закрыть</span>
      </div>
    </Command.Dialog>
  );
}
