// Временный экран, пока его этап не собран (спека S2 § 10). Уходит на этапе E.
export function Stub({ name, stage }: { name: string; stage: string }) {
  return (
    <div className="px-9 pt-7">
      <h1 className="font-display m-0 text-[40px] leading-none font-normal">{name}</h1>
      <p className="mt-4 text-dim">Экран собирается на этапе {stage}.</p>
    </div>
  );
}
