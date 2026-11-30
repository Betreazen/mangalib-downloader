// Прогресс UI-SPEC § 3: 10 px, рамка, розовая заливка; `thin` — 5 px без рамки.
import clsx from "clsx";

interface BarProps {
  /** 0..1 */
  value: number;
  thin?: boolean;
  label: string;
  className?: string;
}

export function Bar({ value, thin, label, className }: BarProps) {
  const pct = Math.round(Math.min(1, Math.max(0, value)) * 100);
  return (
    <span
      role="progressbar"
      aria-label={label}
      aria-valuenow={pct}
      aria-valuemin={0}
      aria-valuemax={100}
      className={clsx("block bg-bg-deep", thin ? "h-[5px] bg-hover" : "h-2.5 border-[1.5px] border-rule", className)}
    >
      <i className="block h-full bg-accent-2 transition-[width] duration-300" style={{ width: `${pct}%` }} />
    </span>
  );
}
