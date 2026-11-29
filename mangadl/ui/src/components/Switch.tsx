// Переключатель UI-SPEC § 3: квадратный 40×22, белая рамка; вкл. — розовая
// заливка, бегунок справа. Radix даёт роль switch и клавиатуру.
import { Switch as R } from "radix-ui";

export function Switch({ checked, onChange, label, hideLabel }: { checked: boolean; onChange: (v: boolean) => void; label: string; hideLabel?: boolean }) {
  return (
    <label className="inline-flex cursor-pointer items-center gap-2.5 text-[14px] font-semibold">
      <R.Root
        checked={checked}
        onCheckedChange={onChange}
        className="relative h-[22px] w-10 shrink-0 cursor-pointer border-2 border-rule bg-bg-deep data-[state=checked]:bg-accent-2"
      >
        <R.Thumb className="absolute top-0.5 left-0.5 block h-3.5 w-3.5 bg-fg-2 transition-transform data-[state=checked]:translate-x-[18px] data-[state=checked]:bg-[#0a0b0f]" />
      </R.Root>
      {hideLabel ? <span className="sr-only">{label}</span> : label}
    </label>
  );
}
