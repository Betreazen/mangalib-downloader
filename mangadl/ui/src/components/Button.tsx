// Кнопки UI-SPEC § 3: основная — «оттиск» (подъём на hover, вдавливание на
// нажатии), вторичная — контур, опасная — красный контур.
import clsx from "clsx";
import type { ButtonHTMLAttributes } from "react";

type Variant = "primary" | "secondary" | "danger" | "ghost";

interface ButtonProps extends ButtonHTMLAttributes<HTMLButtonElement> {
  variant?: Variant;
  size?: "md" | "sm";
  /** Вторая строка мелким текстом: «лучший источник: ReManga». */
  sub?: string;
  /** Классы второй строки (например, `mob:hidden` — на телефоне без неё). */
  subClassName?: string;
}

const base =
  "inline-flex cursor-pointer select-none items-center justify-center gap-2 border-2 transition-[transform,box-shadow,border-color] duration-100 disabled:cursor-not-allowed disabled:opacity-50 focus-visible:outline-offset-3";

const variants: Record<Variant, string> = {
  primary:
    "font-display bg-accent text-accent-fg border-rule shadow-[4px_4px_0_var(--rule)] [@media(hover:hover)]:enabled:hover:-translate-x-px [@media(hover:hover)]:enabled:hover:-translate-y-px [@media(hover:hover)]:enabled:hover:shadow-[5px_5px_0_var(--rule)] enabled:active:translate-x-[3px] enabled:active:translate-y-[3px] enabled:active:shadow-[1px_1px_0_var(--rule)]",
  secondary: "font-semibold text-fg border-rule-soft [@media(hover:hover)]:enabled:hover:border-fg",
  danger: "font-semibold text-crit border-crit/60 [@media(hover:hover)]:enabled:hover:border-crit",
  ghost: "font-medium text-fg border-transparent [@media(hover:hover)]:enabled:hover:border-rule-soft",
};

const sizes = {
  md: { primary: "px-[22px] py-3 text-[15px]", other: "px-[18px] py-[11px] text-sm" },
  sm: { primary: "px-3 py-1.5 text-[13px]", other: "px-2.5 py-[5px] text-xs" },
};

export function Button({ variant = "secondary", size = "md", sub, subClassName, className, children, ...rest }: ButtonProps) {
  const pad = sizes[size][variant === "primary" ? "primary" : "other"];
  return (
    <button type="button" className={clsx(base, variants[variant], pad, sub && "flex-col gap-0.5", className)} {...rest}>
      {children}
      {sub && <span className={clsx("font-sans text-[11px] font-medium opacity-80", subClassName)}>{sub}</span>}
    </button>
  );
}
