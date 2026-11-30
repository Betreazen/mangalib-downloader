// Полоса инвентаря «Где лежит» (UI-SPEC § 3): шкала глав 1 → N, отрезки
// зелёные — этот ПК, синие — другие устройства.
import clsx from "clsx";
import { range } from "../lib/format";

interface Props {
  device: string;
  ranges: [number, number][];
  total: number;
  thisDevice: boolean;
  /** Подпись справа; по умолчанию — отрезки. */
  note?: string;
}

export function InventoryStrip({ device, ranges, total, thisDevice, note }: Props) {
  const spans = ranges.map(([a, b]) => range(a, b)).join(", ");
  const label = note ?? spans;
  return (
    <div className="grid grid-cols-[120px_minmax(0,1fr)_120px] items-center gap-3.5 text-[14px]">
      <span>{device}</span>
      <span
        role="img"
        aria-label={`${device}: главы ${spans}`}
        className="relative h-3.5 border-[1.5px] border-rule bg-bg-deep [background-image:repeating-linear-gradient(90deg,transparent_0_9px,var(--hover)_9px_10px)]"
      >
        {ranges.map(([a, b]) => (
          <i
            key={`${a}-${b}`}
            className={clsx("absolute inset-y-0", thisDevice ? "bg-ok" : "bg-accent")}
            style={{ left: `${((a - 1) / total) * 100}%`, width: `${((b - a + 1) / total) * 100}%` }}
          />
        ))}
      </span>
      <span className="num text-[12px] text-dim">{label}</span>
    </div>
  );
}

/** Номера глав → сплошные отрезки: [1,2,3,7,8] → [[1,3],[7,8]]. */
export function toRanges(nums: number[]): [number, number][] {
  const s = [...new Set(nums.filter(Number.isFinite).map(Math.floor))].sort((a, b) => a - b);
  const out: [number, number][] = [];
  for (const n of s) {
    const last = out[out.length - 1];
    if (last && n === last[1] + 1) last[1] = n;
    else out.push([n, n]);
  }
  return out;
}
