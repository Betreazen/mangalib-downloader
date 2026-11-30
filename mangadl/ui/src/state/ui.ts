// UI-флаги, которые нужны в разных местах дерева: палитра и панель загрузок.
import { create } from "zustand";

interface UiState {
  palette: boolean;
  downloads: boolean;
  set: (p: Partial<Omit<UiState, "set">>) => void;
}

export const useUi = create<UiState>((set) => ({ palette: false, downloads: false, set }));
