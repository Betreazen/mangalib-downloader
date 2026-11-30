// Обложка UI-SPEC § 3: 3:4, рамка 2 px; без картинки (или если та не
// загрузилась) — растровая заглушка с названием. Вариант заливки — от названия.
import clsx from "clsx";
import { useState, type CSSProperties } from "react";

const FILLS = [
  "bg-accent",
  "bg-accent-2",
  "bg-[#e9eaf0]", // бумажная плашка в обеих темах: подпись на ней всегда тёмная
  // Дуплекс: растр поверх диагонали; размер растра — только первому слою.
  "[background-image:radial-gradient(var(--dot)_1.2px,transparent_1.5px),linear-gradient(135deg,var(--accent)_50%,var(--accent-2)_50%)] ![background-size:7px_7px,100%_100%]",
];

// FNV-1a: равномернее раскладывает названия по вариантам заливки.
const hash = (s: string) => [...s].reduce((h, c) => Math.imul(h ^ c.charCodeAt(0), 16777619) >>> 0, 2166136261);

interface CoverProps {
  title: string;
  src?: string | null;
  className?: string;
  /** Размер подписи заглушки, px; 0 — без подписи (мелкие обложки). */
  label?: number;
  dim?: boolean;
  thin?: boolean;
  style?: CSSProperties;
}

export function Cover({ title, src, className, label = 15, dim, thin, style }: CoverProps) {
  const [broken, setBroken] = useState(false);
  const fill = FILLS[hash(title) % FILLS.length];
  return (
    <div
      className={clsx(
        "relative aspect-[3/4] max-w-full shrink-0 overflow-hidden border-rule",
        thin ? "border-[1.5px]" : "border-2",
        dim && "opacity-45",
        className,
      )}
      style={style}
    >
      {src && !broken ? (
        <img src={src} alt="" loading="lazy" onError={() => setBroken(true)} className="h-full w-full object-cover" />
      ) : (
        <div className={clsx("halftone flex h-full items-end", fill)} aria-hidden="true">
          {label > 0 && (
            <b className="font-display p-2 font-normal leading-[1.05] text-[#0a0b0f]" style={{ fontSize: label }}>
              {title}
            </b>
          )}
        </div>
      )}
    </div>
  );
}
