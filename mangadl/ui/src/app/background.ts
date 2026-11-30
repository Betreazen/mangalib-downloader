// Фоновое поведение приложения: Wake Lock на время скачки, трей и
// уведомления, удалённые команды S4. Клиентский трекер (D15) с S4-03 крутит
// Rust (autodl.rs: при старте и раз в trackerHours, по правилам устройства) —
// фронт его не дублирует, только «Проверить сейчас» из трея.
import { useEffect } from "react";
import { call, has, on } from "../ipc/api";
import type { AutoOutcome, Incoming, LibraryTitleDetail } from "../ipc/types";
import { routeOf, selectChapters, syncInvalidates } from "../lib/remote";
import { device } from "../state/device";
import type { Job } from "../state/downloads";
import { navigate } from "./hashLocation";
import { createWakeLock } from "../lib/wakeLock";
import { downloads, queryClient } from "./runtime";

const wake = createWakeLock();
downloads.store.subscribe((s) => wake.set(!!s.job));
document.addEventListener("visibilitychange", () => {
  if (document.visibilityState === "visible") wake.onVisible();
});

// ---- S4: трей и уведомления (D26) ----

// «Проверить сейчас» из меню трея.
on("tray://check-now", () => {
  const root = device.getState().outputRoot;
  if (root)
    void call("tracker_check_now", { outputRoot: root })
      .catch(() => {}) // как в v2: ошибки (в т.ч. «уже идёт») молча
      .finally(() => void queryClient.invalidateQueries({ queryKey: ["tracker"] }));
});

/** dir тайтла по uid — из уже загруженных library_title (Главная, Моё их держат). */
export function dirByUid(uid: string): string | undefined {
  const hit = queryClient
    .getQueriesData<LibraryTitleDetail>({ queryKey: ["library"] })
    .find(([, d]) => d?.meta?.uid === uid);
  return hit ? String(hit[0][3]) : undefined;
}

// Клик по системному уведомлению открывает нужный экран.
const openRoute = (route: string | null) => {
  const to = routeOf(route, dirByUid);
  if (to) navigate(to);
};
on("notify://open", ({ route }) => openRoute(route));
// Телефон: нажатие запустило приложение — маршрут ждал, пока фронт поднимется (S5).
void call("notify_take_route").then(openRoute, () => {});

// Ник сменили на другом устройстве: профиль, аватар и сайдбар читают auth_status.
on("auth://nick", () => void queryClient.invalidateQueries({ queryKey: ["auth"] }));

// ---- S4: синк приносит инвентарь, устройства и статусы команд ----

// Устройства — не на каждый синк (D65): живут минуту (useDevices) и
// перечитываются в Настройках и после «Выйти на нём».
on("sync://done", () => void queryClient.invalidateQueries({ predicate: (q) => syncInvalidates(q.queryKey) }));
on("remote://state", () => void queryClient.invalidateQueries({ queryKey: ["s4", "sent"] }));
// Итоги автоскачки копятся за сессию: «Вышли новые главы» на Главной.
on("tracker://auto", (outs) => {
  queryClient.setQueryData<AutoOutcome[]>(["auto-outcomes"], (old = []) => [...outs, ...old.filter((o) => !outs.some((n) => n.uid === o.uid))]);
  void queryClient.invalidateQueries({ queryKey: ["library"] });
});

// ---- S4: команды «скачать на этом устройстве» с другого устройства ----

const taken = new Set<string>();

async function fromLabel(id: string): Promise<string> {
  const list = await queryClient.fetchQuery({ queryKey: ["s4", "devices"], queryFn: () => call("devices_list") }).catch(() => []);
  const d = list.find((x) => x.id === id);
  if (!d) return "с другого устройства";
  return /android|ios/i.test(d.platform) ? "с телефона" : `с «${d.name}»`;
}

const report = (id: string, r: Parameters<typeof call<"remote_command_report">>[1]["report"]) =>
  call("remote_command_report", { id, report: r }).catch(() => {});

/** Команда → задача очереди: главы спрашиваем у сайта сейчас (команда могла лежать дни). */
async function accept(inc: Incoming) {
  if (taken.has(inc.id)) return;
  taken.add(inc.id);
  const c = inc.command;
  try {
    const all = await call("get_chapters", { sourceId: c.source_id, mangaId: c.manga_id });
    const list = selectChapters(all, c.select, c.branch_id).filter((ch) => !ch.paid);
    if (list.length === 0) return void report(inc.id, { state: "done", done: 0 });
    downloads.enqueue([
      { outputRoot: device.getState().outputRoot, title: c.title, sourceId: c.source_id, mangaId: c.manga_id, cover: c.cover_url || null, chapters: list, adult: null, origin: await fromLabel(c.from), remoteId: inc.id },
    ]);
  } catch (e) {
    void report(inc.id, { state: "failed", error: String(e) });
  }
}

on("remote://command", (inc) => void accept(inc));
on("remote://cancel", ({ id }) => {
  // Отменить можно только то, что ещё ждёт: идущую главу докачаем.
  const t = downloads.store.getState().queue.find((x) => x.remoteId === id);
  if (!t) return;
  downloads.remove(t.id);
  void report(id, { state: "cancelled" });
});

/** Итог задачи из очереди — отправителю команды. */
export function remoteReport(j: Job) {
  if (!j.remoteId) return;
  const r = j.report;
  if (j.status === "error" || !r) return void report(j.remoteId, { state: "failed", error: j.error ?? "ошибка" });
  if (r.cancelled) return void report(j.remoteId, { state: "cancelled" });
  // Пауза: остаток вернулся в очередь с тем же remoteId — итог отправим по нему.
  if (r.paused) return;
  void report(j.remoteId, { state: "done", done: r.chapters_done, failed: r.chapters_failed, locked: r.chapters_locked });
}
downloads.store.subscribe((s, prev) => {
  if (s.history[0] && s.history[0] !== prev.history[0]) remoteReport(s.history[0]);
});

/** После входа: принятые раньше и не законченные команды (перезапуск, сон). */
export function useRemote(enabled: boolean) {
  useEffect(() => {
    if (!enabled) return;
    void call("remote_commands_pending")
      .then((list) => list.forEach((inc) => void accept(inc)))
      .catch(() => {});
  }, [enabled]);
}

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
    if (fresh && fresh !== prev.history[0] && fresh.status === "done" && fresh.report && !fresh.report.cancelled && !fresh.report.paused) {
      void call("notify_show", {
        note: { title: "Скачано", body: `${fresh.title}: ${fresh.report.chapters_done} гл.`, route: `/title?dir=${encodeURIComponent(fresh.report.output_dir)}` },
      }).catch(() => {});
    }
  });
}
