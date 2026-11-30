// Аватар из ника (D20, UI-SPEC § 3): две половины дуплекса + растр + первая
// буква в плашке. Без сети и без данных Google.
export function Avatar({ nick, size = 34 }: { nick: string; size?: number }) {
  return (
    <span
      aria-hidden="true"
      className="flex shrink-0 items-center justify-center border-2 border-rule"
      style={{
        width: size,
        height: size,
        backgroundImage: "radial-gradient(#0a0b0f 1.5px, transparent 1.8px), linear-gradient(90deg, var(--accent-2) 50%, var(--accent) 50%)",
        backgroundSize: "6px 6px, 100% 100%",
      }}
    >
      <b className="font-display bg-[#e9eaf0] px-[3px] font-normal text-[#0a0b0f]" style={{ fontSize: size * 0.44 }}>
        {(nick[0] ?? "?").toUpperCase()}
      </b>
    </span>
  );
}
