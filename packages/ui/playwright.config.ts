import { defineConfig } from "@playwright/test";

const port = Number(process.env.UI_HARNESS_PORT ?? 5390);

/**
 * Spec 104 T038: every component fixture alone, through the layout rules.
 * `pnpm -F @thunderforge/ui test:layout`; `LAYOUT_COMPONENT=<part of a
 * key>` narrows it (`LAYOUT_COMPONENT=button/`).
 */
export default defineConfig({
  testDir: ".",
  testMatch: /(layout|section-stream)\.spec\.ts$/,
  // Per port, so runs side by side do not empty each other's results.
  outputDir: `test-results/layout-${port}`,
  fullyParallel: true,
  workers: process.env.LAYOUT_WORKERS
    ? Number(process.env.LAYOUT_WORKERS)
    : "50%",
  forbidOnly: !!process.env.CI,
  reporter: [["list"]],
  timeout: 60_000,
  use: {
    baseURL: `http://127.0.0.1:${port}`,
    browserName: "chromium",
    contextOptions: { reducedMotion: "reduce" },
  },
  webServer: {
    command: `pnpm exec vite build -c harness/vite.config.ts --logLevel warn && pnpm exec vite preview -c harness/vite.config.ts --host 127.0.0.1`,
    url: `http://127.0.0.1:${port}/?list`,
    reuseExistingServer: false,
    timeout: 120_000,
  },
});
