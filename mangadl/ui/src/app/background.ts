// Фоновое поведение приложения (перенос App.svelte v2): Wake Lock на время
// скачки и клиентский трекер — при старте и раз в trackerHours (D15: сайты,
// которые сервер не проверяет, по-прежнему смотрит клиент).
import { useEffect } from "react";
import { call, has, on } from "../ipc/api";
import { device } from "../state/device";
import { navigate } from "./hashLocation";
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

// ---- S4: трей и уведомления (D26) ----

// «Проверить сейчас» из меню трея.
on("tray://check-now", () => {
  const root = device.getState().outputRoot;
  if (root) void call("tracker_check_now", { outputRoot: root }).catch(() => {});
});
// Клик по системному уведомлению открывает нужный экран.
on("notify://open", ({ route }) => navigate(route));

if (has("tray_status")) {
  let last = "";
  downloads.store.subscribe((s, prev) => {
    // Подсказка трея: «качается: Берсерк 2/12», пусто — просто MangaDL.
    const p = s.job?.progress;
    const text = s.job ? `качается: ${s.job.title}${p ? ` ${p.chapters_done + 1}/${p.chapters_total}` : ""}` : "";
    if (text !== last) {
      last = text;
      void call("tray_status", { text }).catch(() => {});
    }
    // Готовая задача — системное уведомление (показывать ли, решает S4).
    const fresh = s.history[0];
    if (fresh && fresh !== prev.history[0] && fresh.status === "done" && fresh.report && !fresh.report.cancelled) {
      void call("notify_show", {
        note: { title: "Скачано", body: `${fresh.title}: ${fresh.report.chapters_done} гл.`, route: `/title?dir=${encodeURIComponent(fresh.report.output_dir)}` },
      }).catch(() => {});
    }
  });
}
