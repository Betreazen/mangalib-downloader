// Playwright против vite + фейковый IPC (спека S2 § 11.3). Порт S2 — 5173;
// env PW_PORT — свой порт, чтобы параллельные прогоны (разные worktree) не
// подхватывали чужой vite через reuseExistingServer.
import { defineConfig } from "@playwright/test";

const port = Number(process.env.PW_PORT ?? 5173);

export default defineConfig({
  testDir: "e2e",
  outputDir: "test-results",
  fullyParallel: true,
  reporter: [["list"]],
  use: {
    baseURL: `http://localhost:${port}`,
    viewport: { width: 1280, height: 820 },
    reducedMotion: "reduce",
    locale: "ru-RU",
  },
  expect: { toHaveScreenshot: { maxDiffPixelRatio: 0.002 } },
  webServer: {
    command: `npx vite --mode fake --port ${port} --strictPort`,
    url: `http://localhost:${port}`,
    reuseExistingServer: true,
  },
});
