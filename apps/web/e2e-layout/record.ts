import { appendFileSync, mkdirSync } from "node:fs";
import path from "node:path";
import { test } from "@playwright/test";
import { repoRoot } from "./repo";
import type { Finding, ScreenLabel } from "@thunderforge/layout-fit";

/**
 * Spec 104 FR-016: every measured screen and its findings, known ones
 * included, one JSON line each, so the run's end (`known-report.ts`, or
 * `scripts/layout-full.mjs` across shards) can tell a recorded problem that
 * no longer occurs.
 */
export const SCREENS_DIR = path.join(
  repoRoot(),
  // Outside every shard's output directory, which Playwright empties when
  // the shard starts (`scripts/layout-full.mjs` runs several at once).
  "apps/web/test-results/layout-screens",
);

/** The demo worlds `global-setup.ts` writes for world pages (`demo.ts`). */
export const WORLDS_DIR = path.join(
  repoRoot(),
  "apps/web/test-results/layout-worlds",
);

export function recordScreen(screen: ScreenLabel, findings: Finding[]): void {
  mkdirSync(SCREENS_DIR, { recursive: true });
  const shard = (process.env.LAYOUT_SHARD ?? "0").replace("/", "of");
  const file = path.join(
    SCREENS_DIR,
    `${shard}-${test.info().parallelIndex}.jsonl`,
  );
  appendFileSync(file, `${JSON.stringify({ screen, findings })}\n`);
}
