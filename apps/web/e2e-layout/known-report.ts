/**
 * Spec 104 FR-016 (US6): after a run, the known-problems record is judged
 * against every screen the run measured. An entry that matched nothing on
 * screens it could have matched is stale: the problem is fixed, and the
 * entry must go, so the record only ever shrinks.
 *
 * Plain Node (no Playwright), so `scripts/layout-full.mjs` can judge the
 * records of every shard at once; `global-teardown.ts` judges a single run.
 */
import { readdirSync, readFileSync } from "node:fs";
import path from "node:path";
import { entryKey, judgeKnown } from "@thunderforge/layout-fit/known";
import type {
  Finding,
  KnownProblem,
  ScreenLabel,
} from "@thunderforge/layout-fit";

export interface KnownReport {
  screens: number;
  stale: KnownProblem[];
  unreasoned: KnownProblem[];
}

export function judgeRun(screensDir: string, knownFile: string): KnownReport {
  const covered: ScreenLabel[] = [];
  const findings: Finding[] = [];
  let files: string[] = [];
  try {
    files = readdirSync(screensDir).filter((f) => f.endsWith(".jsonl"));
  } catch {
    // No screen measured: nothing can be judged stale.
  }
  for (const file of files) {
    for (const line of readFileSync(path.join(screensDir, file), "utf8")
      .split("\n")
      .filter(Boolean)) {
      const record = JSON.parse(line) as {
        screen: ScreenLabel;
        findings: Finding[];
      };
      covered.push(record.screen);
      findings.push(...record.findings);
    }
  }
  const known = JSON.parse(readFileSync(knownFile, "utf8")) as KnownProblem[];
  const judged = judgeKnown(findings, known, covered);
  return {
    screens: covered.length,
    stale: judged.stale,
    unreasoned: judged.unreasoned,
  };
}

/** The message a failing report gives, or null when the record holds. */
export function describeReport(report: KnownReport): string | null {
  const lines: string[] = [];
  for (const entry of report.stale) {
    lines.push(
      `  stale: ${entryKey(entry)}\n    matched nothing on ${report.screens} measured screen(s); the problem is gone, remove the entry`,
    );
  }
  for (const entry of report.unreasoned) {
    lines.push(`  no reason: ${entryKey(entry)}`);
  }
  return lines.length
    ? `known-problems.json is out of date:\n${lines.join("\n")}`
    : null;
}
