// Vite-сборка Svelte-фронта. Dev-сервер на 5173 (devUrl в tauri.conf.json);
// прод-сборка кладётся в dist/ и вшивается в бинарь mangadl-tauri.
import { defineConfig } from "vite";
import { svelte } from "@sveltejs/vite-plugin-svelte";

export default defineConfig({
  plugins: [svelte()],
  clearScreen: false,
  server: { port: 5173, strictPort: true },
});
