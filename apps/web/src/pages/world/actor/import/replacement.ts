/**
 * Spec 120 User Story 6: is this sheet a different character?
 *
 * A player whose character died uploads their new one onto the same seat.
 * The plan already says both things the question needs: the name the sheet
 * would give the character (its `actor.label` field, after any correction
 * the person made in the review) and what the character holds today (each
 * field's `old`, and whether a sheet was brought in before).
 *
 * The rule (FR-024, FR-025):
 *
 * - Names are compared lower-cased, trimmed, with runs of spaces as one.
 * - A character that was never filled in is not asked about: no sheet
 *   brought in before, and fewer than three of the sheet's values held
 *   today (the name aside). That is a placeholder such as spec 118's "ex",
 *   and the review's own name choice covers it.
 * - Anything else with another name is asked about.
 */
import type { SheetImportPlan } from "@/api/sheetImport";

/** Fewer held values than this, with no import history: a placeholder. */
export const FILLED_IN_AT = 3;

const NAME_TARGET = "actor.label";

export function normalisedName(name: string): string {
  return name.trim().replace(/\s+/g, " ").toLowerCase();
}

const present = (value: unknown) =>
  value !== null &&
  value !== undefined &&
  value !== "" &&
  !(Array.isArray(value) && value.length === 0);

export interface Replacement {
  /** The name the sheet would give the character; null if it gives none. */
  sheetName: string | null;
  differs: boolean;
  filledIn: boolean;
  /** Ask the replacement question before accepting. */
  ask: boolean;
  /** Every play value, for a replacement's full overwrite (FR-027). */
  overwriteAll: string[];
}

export function replacementFor(
  currentName: string,
  plan: Pick<
    SheetImportPlan,
    "fields" | "keptInPlay" | "isReimport" | "playStateTargets"
  >,
): Replacement {
  const nameField = plan.fields.find((field) => field.target === NAME_TARGET);
  const sheetName =
    typeof nameField?.new === "string" && nameField.new.trim() !== ""
      ? nameField.new.trim()
      : null;
  const differs =
    sheetName !== null &&
    normalisedName(sheetName) !== normalisedName(currentName);
  const held = plan.fields.filter(
    (field) => field.target !== NAME_TARGET && present(field.old),
  ).length;
  const filledIn = plan.isReimport || held >= FILLED_IN_AT;
  return {
    sheetName,
    differs,
    filledIn,
    ask: differs && filledIn,
    // Every play-state target the system declares, read or not: one the
    // sheet leaves blank starts fresh (the server takes the old value off).
    overwriteAll: [
      ...new Set([
        ...plan.keptInPlay.map((row) => row.target),
        ...(plan.playStateTargets ?? []),
      ]),
    ].sort(),
  };
}
