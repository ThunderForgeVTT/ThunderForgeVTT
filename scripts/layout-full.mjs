#!/usr/bin/env node
/**
 * Spec 104 FR-017b (T047): the layout suite's full grid, every covered route
 * at every width, theme, content set and role, split into shards that run at
 * once, then judged together for stale known problems (FR-016).
 *
 *   pnpm e2e:layout:full                     # LAYOUT_SHARDS=4 by default
 *   LAYOUT_SHARDS=2 LAYOUT_ROUTE=/admin pnpm e2e:layout:full
 *
 * The narrowing variables of the suite (LAYOUT_ROUTE, LAYOUT_WIDTH,
 * LAYOUT_THEME, LAYOUT_CONTENT, LAYOUT_ROLE) pass through. LAYOUT_SKIP_BUILD=1
 * reuses the apps' last builds. Each shard gets its own ports and output
 * directory; logs go to apps/web/test-results/layout-shard-<i>.log.
 */
import { execFileSync, spawn } from "node:child_process";
import { mkdirSync, openSync, rmSync } from "node:fs";
import { availableParallelism } from "node:os";
import path from "node:path";
import { fileURLToPath } from "node:url";
import {
  describeReport,
  judgeRun,
} from "../apps/web/e2e-layout/known-report.ts";

const root = path.resolve(path.dirname(fileURLToPath(import.meta.url)), "..");
const web = path.join(root, "apps/web");
const results = path.join(web, "test-results");
const screens = path.join(results, "layout-screens");
const worlds = path.join(results, "layout-worlds");

const shards = Number(process.env.LAYOUT_SHARDS ?? 4);
const workers = Number(
  process.env.LAYOUT_WORKERS ??
    Math.max(2, Math.floor(availableParallelism() / 2 / shards)),
);

const run = (cmd, args, opts = {}) =>
  execFileSync(cmd, args, { stdio: "inherit", cwd: root, ...opts });

const started = Date.now();
if (process.env.LAYOUT_SKIP_BUILD !== "1") {
  run("pnpm", ["-F", "@thunderforge/web", "run", "build"]);
  run("pnpm", ["-F", "@thunderforge/demo", "run", "build"]);
}
rmSync(screens, { recursive: true, force: true });
run(process.execPath, [
  path.join(root, "apps/demo/scripts/layout-worlds.mjs"),
  worlds,
]);
mkdirSync(results, { recursive: true });

console.log(
  `layout: ${shards} shard(s) × ${workers} worker(s), full tier, and the component suite`,
);

/** The components of `@thunderforge/ui`, alone (US8), beside the pages. */
function components() {
  const log = path.join(results, "layout-components.log");
  const child = spawn("pnpm", ["-F", "@thunderforge/ui", "test:layout"], {
    cwd: root,
    stdio: ["ignore", openSync(log, "w"), openSync(log, "a")],
    env: {
      ...process.env,
      LAYOUT_WORKERS: String(workers),
      UI_HARNESS_PORT: String(5390 + shards * 2),
    },
  });
  return new Promise((resolve) =>
    child.on("exit", (code) => {
      console.log(`components: exit ${code}  (${log})`);
      resolve(code ?? 1);
    }),
  );
}

const exits = await Promise.all([
  components(),
  ...Array.from({ length: shards }, (_, i) => {
    const log = path.join(results, `layout-shard-${i + 1}.log`);
    const child = spawn(
      "pnpm",
      ["exec", "playwright", "test", "-c", "e2e-layout/playwright.config.ts"],
      {
        cwd: web,
        stdio: ["ignore", openSync(log, "w"), openSync(log, "a")],
        env: {
          ...process.env,
          LAYOUT_TIER: "full",
          LAYOUT_SKIP_BUILD: "1",
          LAYOUT_SHARDED: "1",
          LAYOUT_SKIP_WORLDS: "1",
          LAYOUT_KEEP_SCREENS: "1",
          LAYOUT_SHARD: `${i + 1}/${shards}`,
          LAYOUT_WORKERS: String(workers),
          LAYOUT_OUT: `layout-shard-${i + 1}`,
          LAYOUT_WEB_PORT: String(5380 + i * 2),
          LAYOUT_DEMO_PORT: String(5381 + i * 2),
        },
      },
    );
    return new Promise((resolve) =>
      child.on("exit", (code) => {
        console.log(`shard ${i + 1}/${shards}: exit ${code}  (${log})`);
        resolve(code ?? 1);
      }),
    );
  }),
]);

const report = judgeRun(
  screens,
  path.join(web, "e2e-layout/known-problems.json"),
);
const message = describeReport(report);
const seconds = Math.round((Date.now() - started) / 1000);
console.log(
  `layout: ${report.screens} screen(s) measured in ${Math.floor(seconds / 60)}m${seconds % 60}s`,
);
if (message) console.error(message);
process.exit(exits.some((code) => code !== 0) || message ? 1 : 0);
