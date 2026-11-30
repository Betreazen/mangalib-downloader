// Vite-сборка React-фронта. Dev-сервер на 5173 (devUrl в tauri.conf.json, порт S2);
// прод-сборка кладётся в dist/ и вшивается в бинарь mangadl-tauri.
// `--mode fake` (.env.fake) включает фейковый IPC — для работы без Tauri и e2e.
import { defineConfig } from "vitest/config";
import react from "@vitejs/plugin-react";
import tailwindcss from "@tailwindcss/vite";

export default defineConfig({
  plugins: [react(), tailwindcss()],
  clearScreen: false,
  server: { port: 5173, strictPort: true },
  build: { target: "chrome111" },
  test: { include: ["src/**/*.test.ts"] },
});
