import { execFileSync } from "node:child_process";
import { rmSync } from "node:fs";
import path from "node:path";
import { SCREENS_DIR, WORLDS_DIR } from "./record";
import { repoRoot } from "./repo";

/**
 * Spec 104: a run's screen records start empty, so staleness is this run's;
 * and the demo writes the worlds world pages render from (`demo.ts`).
 */
export default function globalSetup(): void {
  if (process.env.LAYOUT_KEEP_SCREENS !== "1") {
    rmSync(SCREENS_DIR, { recursive: true, force: true });
  }
  // `scripts/layout-full.mjs` writes them once for every shard.
  if (process.env.LAYOUT_SKIP_WORLDS === "1") return;
  execFileSync(
    process.execPath,
    [path.join(repoRoot(), "apps/demo/scripts/layout-worlds.mjs"), WORLDS_DIR],
    { stdio: "inherit" },
  );
}
