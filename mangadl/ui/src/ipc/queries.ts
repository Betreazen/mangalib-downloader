// Хуки TanStack Query поверх IPC. Ключ запроса = все его входы (спека § 6.1):
// ответ устаревшего запроса ложится под свой ключ и не подменяет текущий.
import { useMutation, useQueries, useQuery } from "@tanstack/react-query";
import { useEffect } from "react";
import { queryClient } from "../app/runtime";
import { device, useDevice } from "../state/device";
import { call, has } from "./api";
import { hereOf, type Here } from "../lib/here";
import type { AutoOutcome, HistoryKind, LibraryTitleDetail, RecentValue, SyncedSettings, HistoryItem } from "./types";

export const useBootstrap = () =>
  useQuery({ queryKey: ["bootstrap"], queryFn: () => call("app_bootstrap"), staleTime: Infinity });

/** Телефон (Android-сборка: bootstrap.desktop = false). Раскладка — `mob:`,
 * а этот флаг — про возможности и тексты: трей, клавиши, «этот ПК». */
export const usePhone = () => useBootstrap().data?.desktop === false;

/** Подписи «Этот ПК» / «Этот телефон» (lib/here) — по тому же признаку usePhone. */
export const useHere = (): Here => hereOf(usePhone());

export const useAuth = () => useQuery({ queryKey: ["auth"], queryFn: () => call("auth_status") });

export const useSettings = () =>
  useQuery({ queryKey: ["settings"], queryFn: () => call("settings_get"), staleTime: Infinity });

export function usePatchSettings() {
  return useMutation({
    mutationFn: (patch: SyncedSettings) => call("settings_patch", { patch }),
    onMutate: (patch) =>
      queryClient.setQueryData<SyncedSettings>(["settings"], (s) => ({ ...s, ...patch })),
    onSuccess: (s) => queryClient.setQueryData(["settings"], s),
  });
}

/** Папка вывода устройства; пустая → default_output_dir (как в v2). S1 узнаёт о ней через set_output_root. */
export function useOutputRoot(): string {
  const root = useDevice((s) => s.outputRoot);
  const def = useQuery({ queryKey: ["defaultOutputDir"], queryFn: () => call("default_output_dir"), enabled: !root });
  useEffect(() => {
    if (!root && def.data) device.setState({ outputRoot: def.data });
  }, [root, def.data]);
  useEffect(() => {
    if (root) void call("set_output_root", { outputRoot: root }).catch(() => {});
  }, [root]);
  return root;
}

export function useLibrary() {
  const root = useOutputRoot();
  return useQuery({ queryKey: ["library", root], queryFn: () => call("library_list", { outputRoot: root }), enabled: !!root });
}

export function useTitleDetail(dir: string | null) {
  const root = useOutputRoot();
  return useQuery({
    queryKey: ["library", root, "title", dir],
    queryFn: () => call("library_title", { outputRoot: root, dir: dir! }),
    enabled: !!root && !!dir,
  });
}

/** Детали всех тайтлов библиотеки (как Кабинет v2): для «Продолжить» и сводок. */
export function useLibraryDetails() {
  const root = useOutputRoot();
  const list = useLibrary();
  return useQueries({
    queries: (list.data ?? []).map((t) => ({
      queryKey: ["library", root, "title", t.dir],
      queryFn: () => call("library_title", { outputRoot: root, dir: t.dir }),
    })),
    combine: (rs) => ({
      pending: list.isPending || rs.some((r) => r.isPending),
      items: (list.data ?? []).flatMap((t, i) => {
        const d = rs[i]?.data as LibraryTitleDetail | undefined;
        return d ? [{ title: t, detail: d }] : [];
      }),
    }),
  });
}

export const useTracker = () => useQuery({ queryKey: ["tracker", "status"], queryFn: () => call("tracker_status") });

/** Тайтлы аккаунта без папки на этом ПК (S1, D60): прогресс и «отслеживаю» с других устройств. */
export function useNoDirTitles() {
  const root = useOutputRoot();
  return useQuery({
    queryKey: ["library", root, "nodir"],
    queryFn: () => call("titles_without_dir", { outputRoot: root }),
    enabled: !!root && has("titles_without_dir"),
  });
}

/** Состояние тайтла по uid — экран Тайтла без папки. */
export const useUidState = (uid: string | null | undefined) =>
  useQuery({ queryKey: ["uid-state", uid], queryFn: () => call("state_by_uid", { uid: uid! }), enabled: !!uid && has("state_by_uid") });

/** Итоги автоскачки за сессию (копит background.ts из tracker://auto). */
export const useAutoOutcomes = () =>
  useQuery<AutoOutcome[]>({ queryKey: ["auto-outcomes"], queryFn: () => [], staleTime: Infinity });

// ---- S4: устройства и инвентарь (обновляются после синка, см. background.ts) ----

/** Устройства ходят на сервер — не на каждый синк (D65): минута жизни, а
 *  «Мои устройства» в Настройках (`fresh`) перечитывают при открытии. */
export const useDevices = (fresh = false) =>
  useQuery({ queryKey: ["s4", "devices"], queryFn: () => call("devices_list"), staleTime: 60_000, refetchOnMount: fresh ? "always" : true });

/** Сводка по всем тайтлам: uid → устройства. */
export const useInventoryAll = () => useQuery({ queryKey: ["s4", "inventory"], queryFn: () => call("inventory_all") });

export const useInventoryTitle = (uid: string | undefined) =>
  useQuery({ queryKey: ["s4", "inventory", uid], queryFn: () => call("inventory_title", { uid: uid! }), enabled: !!uid });

export const useAutoRule = () => useQuery({ queryKey: ["s4", "rule"], queryFn: () => call("autodl_rule_get") });

/** Мои команды «скачать на другом устройстве» по тайтлу. */
export const useSent = (uid: string | undefined) =>
  useQuery({ queryKey: ["s4", "sent", uid], queryFn: () => call("remote_commands_sent", { uid }), enabled: !!uid });

export function useHistory<V = Record<string, unknown>>(kind: HistoryKind) {
  return useQuery({
    queryKey: ["history", kind],
    queryFn: () => call("history_list", { kind }) as Promise<HistoryItem<V>[]>,
  });
}

export const useRecent = () => useHistory<RecentValue>("recent");
