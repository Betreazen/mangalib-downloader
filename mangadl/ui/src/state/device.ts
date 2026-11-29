// Настройки только этого устройства (спека S2 § 6.4): папка вывода и копия
// темы для первого кадра (inline-скрипт в index.html). Синхронизируемые
// настройки живут в аккаунте (settings_get/patch, S1).
import { createStore } from "zustand/vanilla";
import { useStore } from "zustand";

export const DEVICE_KEY = "mangadl.device.v3";

export interface DeviceSettings {
  outputRoot: string;
  theme: "dark" | "light";
  /** Трей и автозапуск — на устройстве (D26, S1 § 3); включает их S4. */
  tray: boolean;
  autostart: boolean;
  /** Шаг тура после онбординга; null — тура нет. */
  tour: number | null;
}

function load(): DeviceSettings {
  const base: DeviceSettings = { outputRoot: "", theme: "dark", tray: true, autostart: false, tour: null };
  try {
    return { ...base, ...JSON.parse(localStorage.getItem(DEVICE_KEY) ?? "{}") };
  } catch {
    return base; // битый JSON → дефолты (как в v2)
  }
}

export const device = createStore<DeviceSettings>(load);
device.subscribe((s) => localStorage.setItem(DEVICE_KEY, JSON.stringify(s)));

export const useDevice = <T,>(pick: (s: DeviceSettings) => T) => useStore(device, pick);
