import { describe, expect, it } from "vitest";
import { adjustmentText, partLines } from "../OfferPrompt/offerText";
import { reasonText } from "../AttackLog/saveText";

/** Spec 126 US3 (T079): what an adjusted offer and an immune save say. */
describe("an offer's adjusted parts", () => {
  it("names each adjustment with what it rolled and what it does", () => {
    expect(
      partLines([
        { damageType: "slashing", rolled: 7, applied: 7, reasons: [] },
        {
          damageType: "fire",
          rolled: 7,
          applied: 3,
          reasons: ["resistant:fire"],
        },
        {
          damageType: "cold",
          rolled: 9,
          applied: 2,
          reasons: ["half_on_success", "resistant:cold"],
        },
        { damageType: "fire", rolled: 6, applied: 0, reasons: ["immune:fire"] },
        { damageType: null, rolled: 4, applied: 4, reasons: ["untyped"] },
      ]),
    ).toEqual([
      "resistant to fire: 7 → 3",
      "half on a success, resistant to cold: 9 → 2",
      "immune to fire: 6 → 0",
    ]);
  });

  it("says a condition's resistance by the condition", () => {
    expect(adjustmentText("resistant_all:petrified")).toBe(
      "resistant to all damage (Petrified)",
    );
    expect(adjustmentText("vulnerable:bludgeoning")).toBe(
      "vulnerable to bludgeoning",
    );
  });

  it("has nothing to say for an offer without parts", () => {
    expect(partLines(undefined)).toEqual([]);
    expect(partLines(null)).toEqual([]);
  });
});

describe("a save's immune condition", () => {
  it("says it was not offered, and why", () => {
    expect(reasonText("immune_condition:poisoned")).toBe(
      "not offered: immune to poisoned",
    );
  });
});
