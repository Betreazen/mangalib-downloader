// Фоновое поведение приложения (перенос App.svelte v2): Wake Lock на время
// скачки и клиентский трекер — при старте и раз в trackerHours (D15: сайты,
// которые сервер не проверяет, по-прежнему смотрит клиент).
import { useEffect } from "react";
import { call } from "../ipc/api";
import { useOutputRoot, useSettings } from "../ipc/queries";
import { createWakeLock } from "../lib/wakeLock";
import { downloads, queryClient } from "./runtime";

const wake = createWakeLock();
downloads.store.subscribe((s) => wake.set(!!s.job));
document.addEventListener("visibilitychange", () => {
  if (document.visibilityState === "visible") wake.onVisible();
});

export function useTracker(enabled: boolean) {
  const root = useOutputRoot();
  const hours = useSettings().data?.trackerHours ?? 6;
  useEffect(() => {
    if (!enabled || !root) return;
    const check = () =>
      call("tracker_check_now", { outputRoot: root })
        .catch(() => {}) // как в v2: ошибки (в т.ч. «уже идёт») молча
        .finally(() => void queryClient.invalidateQueries({ queryKey: ["tracker"] }));
    void check();
    const id = setInterval(check, hours * 3600_000);
    return () => clearInterval(id);
  }, [enabled, root, hours]);
}
