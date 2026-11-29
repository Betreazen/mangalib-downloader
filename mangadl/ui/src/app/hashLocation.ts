// Hash-роутинг с query ВНУТРИ hash: `#/title?dir=…`. Штатный useHashLocation
// wouter кладёт query в настоящий `?…` и затирает им `?fake=…` фейка.
import { useSyncExternalStore } from "react";

const subscribe = (cb: () => void) => {
  addEventListener("hashchange", cb);
  return () => removeEventListener("hashchange", cb);
};
const hash = () => location.hash.replace(/^#/, "") || "/";
// Путь всегда с ведущим «/»: иначе ни один маршрут (и редирект) не совпадёт.
const path = () => "/" + (hash().split("?")[0] ?? "").replace(/^\/+/, "");
const search = () => hash().split("?")[1] ?? "";

export function navigate(to: string, { replace = false }: { replace?: boolean } = {}) {
  if (replace) {
    history.replaceState(history.state, "", `#${to}`);
    dispatchEvent(new HashChangeEvent("hashchange"));
  } else {
    location.hash = to;
  }
}

export const useHashPath = (): [string, typeof navigate] => [useSyncExternalStore(subscribe, path), navigate];
export const useHashSearch = () => useSyncExternalStore(subscribe, search);
