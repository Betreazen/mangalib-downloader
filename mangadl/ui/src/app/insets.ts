// Системные отступы телефона → CSS-переменные --safe-t / --safe-b (S5).
// В Android WebView env(safe-area-inset-*) возвращает нули (грабля CLAUDE.md),
// настоящие значения отдаёт мобильный плагин. На ПК плагин отвечает нулями,
// в фейковом IPC (Playwright против vite) команды нет — остаются нули из app.css.
import { invoke } from "@tauri-apps/api/core";

type Insets = { top: number; bottom: number; left: number; right: number };

async function apply(): Promise<void> {
  try {
    const i = await invoke<Insets>("plugin:mangadl-mobile|insets");
    const root = document.documentElement.style;
    root.setProperty("--safe-t", `${i.top}px`);
    root.setProperty("--safe-b", `${i.bottom}px`);
  } catch {
    /* не Tauri / нет плагина — отступов нет */
  }
}

/** Поставить отступы сейчас и пересчитывать при смене размера (поворот, жесты). */
export function watchSafeArea(): void {
  if (!("__TAURI_INTERNALS__" in window)) return;
  void apply();
  window.addEventListener("resize", () => void apply());
}
