// Второстепенные действия героя тайтла: «С главы…» (поповер на ПК) и меню
// «⋯» на телефоне (≤ 700 px) — туда уходят «Недостающее», «С главы» и «куда
// качать», чтобы крупными оставались только «Читать» и «Скачать всё».
import clsx from "clsx";
import { Ellipsis } from "lucide-react";
import { Popover } from "radix-ui";
import { useId, useState, type ReactNode } from "react";
import { Button } from "../../components/Button";

/** Номер главы + «Скачать»; initial — глава, где остановились (с любого устройства). */
export function FromForm({ initial = "", autoFocus, disabled, onPick }: { initial?: string; autoFocus?: boolean; disabled?: boolean; onPick: (n: number) => void }) {
  const [n, setN] = useState(initial);
  const id = useId();
  return (
    <form
      className="flex items-center gap-2"
      onSubmit={(e) => {
        e.preventDefault();
        const v = Number(n);
        if (Number.isFinite(v) && v > 0) onPick(v);
      }}
    >
      <label className="num text-[13px] text-dim" htmlFor={id}>
        гл.
      </label>
      <input
        id={id}
        autoFocus={autoFocus}
        inputMode="decimal"
        value={n}
        disabled={disabled}
        onChange={(e) => setN(e.target.value)}
        className="num w-24 min-w-0 border-2 border-rule-soft bg-bg-deep px-2 py-1.5 text-fg mob:h-10 mob:flex-1"
      />
      <Button type="submit" variant="primary" size="sm" disabled={disabled} className="mob:h-10 mob:px-4">
        Скачать
      </Button>
    </form>
  );
}

/** «С главы…»: поповер с номером главы (ПК). */
export function FromChapter({ disabled, initial, onPick }: { disabled: boolean; initial?: string; onPick: (n: number) => void }) {
  const [open, setOpen] = useState(false);
  return (
    <Popover.Root open={open} onOpenChange={setOpen}>
      <Popover.Trigger asChild>
        <Button disabled={disabled}>С главы…</Button>
      </Popover.Trigger>
      <Popover.Portal>
        <Popover.Content sideOffset={6} align="start" className="z-50 border-2 border-rule bg-panel p-3 shadow-[4px_4px_0_var(--accent)]">
          <FromForm
            autoFocus
            initial={initial}
            onPick={(n) => {
              setOpen(false);
              onPick(n);
            }}
          />
        </Popover.Content>
      </Popover.Portal>
    </Popover.Root>
  );
}

interface MoreMenuProps {
  disabled: boolean;
  lack: number;
  onLack: () => void;
  from?: string;
  onFrom: (n: number) => void;
  /** Выбор «куда качать» — null, если других устройств нет. */
  picker: ReactNode;
  className?: string;
}

/** «⋯» телефона: те же действия, что в ряду ПК, но в компактном меню. */
export function MoreMenu({ disabled, lack, onLack, from, onFrom, picker, className }: MoreMenuProps) {
  const [open, setOpen] = useState(false);
  return (
    <Popover.Root open={open} onOpenChange={setOpen}>
      <Popover.Trigger asChild>
        <Button aria-label="Ещё: недостающее, с главы, куда скачать" className={clsx("!px-0 w-12 self-stretch", className)}>
          <Ellipsis size={20} aria-hidden="true" />
        </Button>
      </Popover.Trigger>
      <Popover.Portal>
        <Popover.Content
          align="end"
          sideOffset={6}
          collisionPadding={16}
          className="z-50 flex w-[min(320px,calc(100vw-32px))] flex-col gap-3 border-2 border-rule bg-panel p-3 shadow-[4px_4px_0_var(--accent)]"
        >
          <Button
            disabled={disabled || lack === 0}
            className="h-11 !py-0"
            onClick={() => {
              setOpen(false);
              onLack();
            }}
          >
            Недостающее · {lack} гл.
          </Button>
          <div className="flex flex-col gap-1.5">
            <span className="eyebrow">С главы</span>
            <FromForm
              initial={from}
              disabled={disabled}
              onPick={(n) => {
                setOpen(false);
                onFrom(n);
              }}
            />
          </div>
          {picker && (
            <div className="flex flex-col gap-1.5">
              <span className="eyebrow">Куда скачать</span>
              {picker}
            </div>
          )}
        </Popover.Content>
      </Popover.Portal>
    </Popover.Root>
  );
}
