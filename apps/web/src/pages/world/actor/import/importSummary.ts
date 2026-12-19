/**
 * Spec 120 FR-018, FR-019: what an upload does, counted. The review shows it
 * above its rows; the character page shows it once after accepting. Derived
 * from the plan the server made, never stored.
 */
import type { SheetImportPlan } from "@/api/sheetImport";
import { changeKind } from "./rows";

export interface ImportSummaryCounts {
  /** Values that change (play values kept are not changes). */
  changed: number;
  /** Spells, features and items new to the character. */
  added: number;
  /** Those no longer on the sheet, which leave the character. */
  removed: number;
  /** Those the world does not hold, or holds differently: the GM decides. */
  staged: number;
  /** Play values kept as they are (hit points, slots spent). */
  kept: number;
  /** Whether the character had a sheet brought in before. */
  isReimport: boolean;
}

export function summarizePlan(
  plan: Pick<
    SheetImportPlan,
    "fields" | "content" | "keptInPlay" | "isReimport"
  >,
  overwrite: readonly string[],
): ImportSummaryCounts {
  const overwritten = new Set(overwrite);
  const keptTargets = new Set(
    plan.keptInPlay
      .map((row) => row.target)
      .filter((target) => !overwritten.has(target)),
  );
  const changed = plan.fields.filter(
    (field) => changeKind(field) !== "same" && !keptTargets.has(field.target),
  ).length;
  const live = plan.content.filter((change) => !change.removed);
  return {
    changed,
    added: live.filter((change) => !change.linked).length,
    removed: plan.content.length - live.length,
    staged: live.filter(
      (change) =>
        change.resolution !== "WORLD" &&
        (!change.linked || change.resolution === "DIFFERS"),
    ).length,
    kept: keptTargets.size,
    isReimport: plan.isReimport,
  };
}

const count = (n: number, one: string, many: string) =>
  `${n} ${n === 1 ? one : many}`;

/** The counts in words, zeroes left out: "4 values change, 2 added". */
export function summaryParts(summary: ImportSummaryCounts): string[] {
  return [
    summary.changed > 0
      ? summary.isReimport
        ? count(summary.changed, "value changes", "values change")
        : count(summary.changed, "value written", "values written")
      : null,
    summary.added > 0 ? `${summary.added} added` : null,
    summary.removed > 0 ? `${summary.removed} removed` : null,
    summary.staged > 0
      ? `${summary.staged} ${summary.staged === 1 ? "awaits" : "await"} the GM`
      : null,
    summary.kept > 0
      ? count(summary.kept, "play value kept", "play values kept")
      : null,
  ].filter((part): part is string => part !== null);
}

/** One sentence for the review's head. */
export function summaryText(summary: ImportSummaryCounts): string {
  const parts = summaryParts(summary);
  if (parts.length === 0) {
    return summary.isReimport
      ? "Nothing changes: the character already matches this sheet."
      : "The sheet writes nothing new.";
  }
  return `${summary.isReimport ? "This upload changes the character" : "The sheet writes the character"}: ${parts.join(", ")}.`;
}
