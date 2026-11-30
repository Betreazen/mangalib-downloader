// Чипы UI-SPEC § 3: mono 11 px, контур 1.5 px; цвет = смысл.
import clsx from "clsx";
import type { ReactNode } from "react";

export type ChipTone = "plain" | "ok" | "go" | "other" | "lock" | "adult" | "mine" | "m";

const tones: Record<ChipTone, string> = {
  plain: "border-rule-soft text-fg-2",
  ok: "border-ok text-ok",
  go: "border-accent-2 text-accent-2-fg",
  other: "border-link text-link",
  lock: "border-warn text-warn",
  adult: "border-accent-2 text-accent-2-fg",
  mine: "border-accent bg-accent text-accent-fg",
  m: "border-link text-link",
};

export function Chip({ tone = "plain", children, className }: { tone?: ChipTone; children: ReactNode; className?: string }) {
  return (
    // На телефоне длинный чип («на «ALEX» гл. 1-244, 246-402») переносится, а не
    // вылезает за карточку; на ПК — в одну строку, как раньше.
    <span
      className={clsx(
        "num max-w-full whitespace-nowrap border-[1.5px] px-2 py-[3px] text-[11px] leading-none mob:whitespace-normal mob:leading-[1.3] mob:[overflow-wrap:anywhere]",
        tones[tone],
        className,
      )}
    >
      {children}
    </span>
  );
}
