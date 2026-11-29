// Человеческие подписи времени и чисел.

/** «только что», «14 мин назад», «3 ч назад», «2 дн назад». ms — unix-мс. */
export function ago(ms: number, now = Date.now()): string {
  const min = Math.round((now - ms) / 60_000);
  if (min < 1) return "только что";
  if (min < 60) return `${min} мин назад`;
  const h = Math.round(min / 60);
  if (h < 24) return `${h} ч назад`;
  return `${Math.round(h / 24)} дн назад`;
}

/** Голоса: ≥1000 → «12.3k», ≥100k без дроби (как fmtVotes v2). */
export function votes(n: number): string {
  if (n >= 100_000) return `${Math.round(n / 1000)}k`;
  if (n >= 1000) return `${(n / 1000).toFixed(1).replace(/\.0$/, "")}k`;
  return String(n);
}

/** Отрезок глав «1–374» или «219». */
export const range = (a: number, b: number) => (a === b ? String(a) : `${a}–${b}`);

/** Русское множественное: plural(5, ["тайтл", "тайтла", "тайтлов"]) → «5 тайтлов». */
export function plural(n: number, [one, few, many]: [string, string, string]): string {
  const d = n % 10;
  const h = n % 100;
  const w = d === 1 && h !== 11 ? one : d >= 2 && d <= 4 && (h < 12 || h > 14) ? few : many;
  return `${n} ${w}`;
}
