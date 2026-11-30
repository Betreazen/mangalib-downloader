// Короткий тур после онбординга (D13): три подсказки, по одной за раз.
import { Button } from "../components/Button";
import { device, useDevice } from "../state/device";

const TIPS: [string, string][] = [
  ["Ищи откуда угодно", "Ctrl K открывает палитру: тайтлы, действия, разделы и поиск по всем сайтам."],
  ["«Моё» — твоя полка", "Всё, что читаешь и отслеживаешь, включая скачанное на других устройствах. +N — вышли новые главы."],
  ["Загрузки внизу слева", "Очередь качается сама. Мини-панель показывает прогресс, клик открывает подробности."],
];

export function Tour() {
  const step = useDevice((d) => d.tour);
  if (step == null || !TIPS[step]) return null;
  const [title, text] = TIPS[step];
  const last = step === TIPS.length - 1;
  return (
    <aside
      role="dialog"
      aria-label={`Подсказка ${step + 1} из ${TIPS.length}`}
      className="fixed bottom-6 left-[260px] z-30 flex w-[340px] flex-col gap-2 border-2 border-rule bg-panel p-4 shadow-[6px_6px_0_var(--accent-2)] max-lg:left-[88px] mob:right-3 mob:left-3 mob:bottom-[calc(var(--tabs-h)+12px)] mob:w-auto"
    >
      <span className="eyebrow">
        {step + 1} / {TIPS.length}
      </span>
      <b className="font-display text-[18px] font-normal">{title}</b>
      <p className="m-0 text-[14px] text-fg-2">{text}</p>
      <div className="mt-1 flex justify-between">
        <Button size="sm" variant="ghost" onClick={() => device.setState({ tour: null })}>
          Пропустить
        </Button>
        <Button size="sm" variant="primary" onClick={() => device.setState({ tour: last ? null : step + 1 })}>
          {last ? "Понятно" : "Дальше"}
        </Button>
      </div>
    </aside>
  );
}
