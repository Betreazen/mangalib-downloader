// Хуки TanStack Query поверх IPC. Ключ запроса = все его входы (спека § 6.1):
// ответ устаревшего запроса ложится под свой ключ и не подменяет текущий.
import { useMutation, useQueries, useQuery } from "@tanstack/react-query";
import { useEffect } from "react";
import { queryClient } from "../app/runtime";
import { device, useDevice } from "../state/device";
import { call, has } from "./api";
import type { HistoryKind, LibraryTitleDetail, RecentValue, SyncedSettings, HistoryItem } from "./types";

export const useBootstrap = () =>
  useQuery({ queryKey: ["bootstrap"], queryFn: () => call("app_bootstrap"), staleTime: Infinity });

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

/** Лента серверного трекера (S3) — только где команда есть (§ 5.4). */
export const useFeed = () =>
  useQuery({ queryKey: ["tracker", "feed"], queryFn: () => call("tracker_feed"), enabled: has("tracker_feed") });

export const useInventory = () =>
  useQuery({ queryKey: ["inventory"], queryFn: () => call("inventory"), enabled: has("inventory") });

export function useHistory<V = Record<string, unknown>>(kind: HistoryKind) {
  return useQuery({
    queryKey: ["history", kind],
    queryFn: () => call("history_list", { kind }) as Promise<HistoryItem<V>[]>,
  });
}

export const useRecent = () => useHistory<RecentValue>("recent");
