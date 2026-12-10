import path from "node:path";
import { describeReport, judgeRun } from "./known-report";
import { SCREENS_DIR } from "./record";
import { repoRoot } from "./repo";

/**
 * Spec 104 FR-016: a run fails when a known problem it could have seen did
 * not occur. A sharded run is judged once, across all shards, by
 * `scripts/layout-full.mjs` (one shard alone cannot tell a fixed problem from
 * one measured on another shard).
 */
export default function globalTeardown(): void {
  if (process.env.LAYOUT_SHARDED === "1") return;
  const message = describeReport(
    judgeRun(
      SCREENS_DIR,
      path.join(repoRoot(), "apps/web/e2e-layout/known-problems.json"),
    ),
  );
  if (message) throw new Error(message);
}
