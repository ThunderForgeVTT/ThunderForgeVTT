import { defineConfig, devices } from "@playwright/test";

/**
 * Spec 104: the layout suite. No server, database or bucket: web-hosted pages
 * are answered by `mock/server.ts`, world pages by the demo's in-browser
 * backend. Kept apart from `apps/web/e2e`, which needs the stack.
 *
 * `LAYOUT_TIER=quick` (default) or `full`; `scripts/layout-full.mjs` shards
 * the full tier. Ports come from the environment so shards do not collide.
 */
const webPort = Number(process.env.LAYOUT_WEB_PORT ?? 5280);
const demoPort = Number(process.env.LAYOUT_DEMO_PORT ?? 5281);
const build = process.env.LAYOUT_SKIP_BUILD === "1" ? "" : "pnpm run build && ";

/** Each shard of `scripts/layout-full.mjs` writes to its own directory. */
const out = `../test-results/${process.env.LAYOUT_OUT ?? "layout"}`;

export default defineConfig({
  testDir: ".",
  testMatch: /.*\.spec\.ts$/,
  outputDir: out,
  fullyParallel: true,
  workers: process.env.LAYOUT_WORKERS
    ? Number(process.env.LAYOUT_WORKERS)
    : "50%",
  forbidOnly: !!process.env.CI,
  reporter: [
    ["list"],
    ["json", { outputFile: `${out}/report.json` }],
  ],
  timeout: process.env.LAYOUT_TIER === "full" ? 120_000 : 60_000,
  globalSetup: "./global-setup.ts",
  globalTeardown: "./global-teardown.ts",
  use: {
    baseURL: `http://127.0.0.1:${webPort}`,
    actionTimeout: 15_000,
    contextOptions: { reducedMotion: "reduce" },
    locale: "en-US",
    timezoneId: "UTC",
    // The web app's asset cache would answer requests the mock never sees.
    serviceWorkers: "block",
    screenshot: "off",
    launchOptions: {
      // No GPU flags: nothing measured here draws the board, and ANGLE on
      // Vulkan refuses screenshots with several workers at once.
      args: ["--font-render-hinting=none"],
      env: {
        ...(process.env as Record<string, string>),
        DBUS_SYSTEM_BUS_ADDRESS:
          "unix:path=/nonexistent/thunderforge-e2e-no-dbus",
      },
    },
  },
  projects: [{ name: "layout", use: { ...devices["Desktop Chrome"] } }],
  webServer: [
    {
      command: `${build}pnpm exec vite preview --host 127.0.0.1 --port ${webPort} --strictPort`,
      cwd: "..",
      url: `http://127.0.0.1:${webPort}/`,
      reuseExistingServer: false,
      timeout: 240_000,
      env: { THUNDERFORGE_WEB_PREVIEW_NO_PROXY: "1" },
    },
    {
      command: `${build}pnpm exec vite preview --strictPort`,
      cwd: "../../demo",
      url: `http://127.0.0.1:${demoPort}/demo/`,
      reuseExistingServer: false,
      timeout: 600_000,
      env: { THUNDERFORGE_DEMO_PORT: String(demoPort) },
    },
  ],
});

export const DEMO_ORIGIN = `http://127.0.0.1:${demoPort}`;
