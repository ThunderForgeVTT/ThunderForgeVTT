import { describe, expect, it } from "vitest";
import type { SheetFieldChange, SheetImportPlan } from "@/api/sheetImport";
import { normalisedName, replacementFor } from "../replacement";

/** Spec 120 User Story 6 (FR-024, FR-025, FR-027). */

const field = (
  target: string,
  old: unknown,
  next: unknown,
): SheetFieldChange => ({
  path: target,
  target,
  old,
  new: next,
  certainty: "READ",
  reason: null,
  source: null,
  playState: false,
});

const plan = (
  over: Partial<SheetImportPlan>,
): Pick<
  SheetImportPlan,
  "fields" | "keptInPlay" | "isReimport" | "playStateTargets"
> => ({
  fields: [],
  keptInPlay: [],
  playStateTargets: [],
  isReimport: false,
  ...over,
});

const filled = [
  field("trait_data.class", "Fighter", "Wizard"),
  field("trait_data.level", 3, 5),
  field("ability_data.strength", 16, 8),
];

describe("normalisedName", () => {
  it("ignores case and spacing", () => {
    expect(normalisedName("  Ex ")).toBe(normalisedName("EX"));
    expect(normalisedName("Isolde   Maraven")).toBe("isolde maraven");
  });
});

describe("replacementFor", () => {
  it("asks when a character brought in before gets a sheet naming someone else", () => {
    const answer = replacementFor(
      "Isolde Maraven",
      plan({
        isReimport: true,
        fields: [field("actor.label", "Isolde Maraven", "Brannoc Vell")],
        keptInPlay: [
          { target: "resource_data.current_hp", current: 3, sheet: 44 },
          { target: "resource_data.hit_dice_used", current: 2, sheet: 0 },
        ],
      }),
    );
    expect(answer).toEqual({
      sheetName: "Brannoc Vell",
      differs: true,
      filledIn: true,
      ask: true,
      overwriteAll: ["resource_data.current_hp", "resource_data.hit_dice_used"],
    });
  });

  it("names every declared play-state target, the ones the sheet leaves blank too", () => {
    const answer = replacementFor(
      "Isolde Maraven",
      plan({
        isReimport: true,
        fields: [field("actor.label", "Isolde Maraven", "Brannoc Vell")],
        keptInPlay: [
          { target: "resource_data.temporary_hp", current: 3, sheet: 0 },
        ],
        playStateTargets: [
          "resource_data.current_hp",
          "resource_data.temporary_hp",
        ],
      }),
    );
    expect(answer.overwriteAll).toEqual([
      "resource_data.current_hp",
      "resource_data.temporary_hp",
    ]);
  });

  it("asks for a hand-made character that holds values, with no import history", () => {
    const answer = replacementFor(
      "Thorin",
      plan({
        fields: [field("actor.label", "Thorin", "Brannoc Vell"), ...filled],
      }),
    );
    expect(answer.ask).toBe(true);
  });

  it("does not ask for a placeholder never filled in (spec 118's 'ex')", () => {
    const answer = replacementFor(
      "ex",
      plan({
        fields: [
          field("actor.label", "ex", "~Nothing~"),
          field("trait_data.level", null, 3),
          field("ability_data.strength", "", 12),
          field("trait_data.languages", [], ["Common"]),
          field("trait_data.class", "Fighter", "Fighter"),
        ],
      }),
    );
    expect(answer.differs).toBe(true);
    expect(answer.filledIn).toBe(false);
    expect(answer.ask).toBe(false);
  });

  it("does not ask when the names differ only in case or spacing", () => {
    const answer = replacementFor(
      "ex",
      plan({ isReimport: true, fields: [field("actor.label", "ex", " EX ")] }),
    );
    expect(answer.ask).toBe(false);
  });

  it("does not ask once the review keeps the current name", () => {
    const answer = replacementFor(
      "Isolde",
      plan({
        isReimport: true,
        fields: [field("actor.label", "Isolde", "Isolde")],
      }),
    );
    expect(answer.ask).toBe(false);
  });

  it("does not ask when the sheet gives no name", () => {
    const answer = replacementFor(
      "Isolde",
      plan({ isReimport: true, fields: filled }),
    );
    expect(answer.sheetName).toBeNull();
    expect(answer.ask).toBe(false);
  });
});
