// Полосы «Где лежит» (UI-SPEC § 3): общая шкала глав lo → hi; зелёные
// отрезки — скачано на этом ПК, синие — на других устройствах. Прогресс
// чтения — отдельная тонкая розовая полоса (ReadStrip), не на этих.
import clsx from "clsx";
import type { ReactNode } from "react";
import { range } from "../lib/format";

export type Seg = [number, number];
/** Шкала полос: глава n — ячейка [n, n+1), всего hi − lo + 1 ячеек. */
export interface Scale {
  lo: number;
  hi: number;
}

/** Шкала от min(1, наименьшей главы) — глава 0 бывает — до max(всего, наибольшей). */
export function scaleOf(strips: Seg[][], total: number): Scale {
  const all = strips.flat();
  const lo = Math.min(1, ...all.map((s) => s[0]));
  return { lo, hi: Math.max(lo, total, ...all.map((s) => s[1])) };
}

/** Отрезок глав → left/width в процентах шкалы (за краями шкалы обрезается). */
export function place([a, b]: Seg, { lo, hi }: Scale): { left: number; width: number } {
  const cells = hi - lo + 1;
  const from = Math.max(a, lo);
  const to = Math.min(b, hi);
  return { left: ((from - lo) / cells) * 100, width: (Math.max(0, to - from + 1) / cells) * 100 };
}

function Bar({ label, thin, children }: { label: string; thin?: boolean; children: ReactNode }) {
  return (
    <span role="img" aria-label={label} className={clsx("relative block", thin ? "h-1.5 bg-hover" : "h-3.5 border-[1.5px] border-rule bg-bg-deep")}>
      {children}
    </span>
  );
}

function Piece({ seg, scale, className }: { seg: Seg; scale: Scale; className: string }) {
  const { left, width } = place(seg, scale);
  // min-w: одна глава из тысячи всё равно видна.
  return <i className={clsx("absolute inset-y-0 min-w-[2px]", className)} style={{ left: `${left}%`, width: `${width}%` }} />;
}

interface Props {
  device: string;
  ranges: Seg[];
  scale: Scale;
  thisDevice: boolean;
}

/** «Этот ПК · скачано гл. 1–115» и полоса скачанного. */
export function InventoryStrip({ device, ranges, scale, thisDevice }: Props) {
  const spans = ranges.map(([a, b]) => range(a, b)).join(", ");
  const label = `${device} · скачано гл. ${spans}`;
  return (
    <div className="flex flex-col gap-1.5">
      <span className="truncate text-[14px]" title={label}>
        {device} <span className="num text-[12px] text-dim">· скачано гл. {spans}</span>
      </span>
      <Bar label={label}>
        {ranges.map((s) => (
          <Piece key={`${s[0]}-${s[1]}`} seg={s} scale={scale} className={thisDevice ? "bg-ok" : "bg-accent"} />
        ))}
      </Bar>
    </div>
  );
}

/** Прогресс чтения на той же шкале: «Чтение · прочитано до гл. 0.2». */
export function ReadStrip({ chapter, scale }: { chapter: string; scale: Scale }) {
  const label = `Чтение · прочитано до гл. ${chapter}`;
  return (
    <div className="flex flex-col gap-1.5">
      <span className="text-[14px]">
        Чтение <span className="num text-[12px] text-dim">· прочитано до гл. {chapter}</span>
      </span>
      <Bar label={label} thin>
        <Piece seg={[scale.lo, Math.floor(Number(chapter))]} scale={scale} className="bg-accent-2" />
      </Bar>
    </div>
  );
}

/** Номера глав → сплошные отрезки: [1,2,3,7,8] → [[1,3],[7,8]]; дробные — в свою целую ячейку (0.2 → 0). */
export function toRanges(nums: number[]): Seg[] {
  const s = [...new Set(nums.filter(Number.isFinite).map(Math.floor))].sort((a, b) => a - b);
  const out: Seg[] = [];
  for (const n of s) {
    const last = out[out.length - 1];
    if (last && n === last[1] + 1) last[1] = n;
    else out.push([n, n]);
  }
  return out;
}
