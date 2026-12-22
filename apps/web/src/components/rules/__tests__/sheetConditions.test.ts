import { describe, expect, it } from "vitest";

import type { WorldSystemCondition } from "@/api/actorConditions";
import { sheetConditions } from "../sheetConditions";

/**
 * Spec 126 T034: what the host hands a system's sheet about the conditions
 * its character holds — names, levels, and what each holds by — read from
 * the token the world store already has, never fetched by the sheet.
 */
const declared = [
  { id: "exhaustion", label: "Exhaustion", maxLevel: 6 },
  { id: "paralyzed", label: "Paralyzed", maxLevel: null },
  { id: "incapacitated", label: "Incapacitated", maxLevel: null },
] as unknown as WorldSystemCondition[];

describe("sheetConditions", () => {
  it("names each held condition, with its level and what implies it", () => {
    expect(
      sheetConditions(
        [
          { id: "exhaustion", level: 2, implied: [] },
          { id: "paralyzed", level: null, implied: [] },
          { id: "incapacitated", level: null, implied: ["paralyzed"] },
        ],
        declared,
      ),
    ).toEqual([
      { id: "exhaustion", name: "Exhaustion", level: 2, impliedBy: [] },
      { id: "paralyzed", name: "Paralyzed", level: null, impliedBy: [] },
      {
        id: "incapacitated",
        name: "Incapacitated",
        level: null,
        impliedBy: ["Paralyzed"],
      },
    ]);
  });

  it("falls back to the id for a condition it cannot name", () => {
    expect(sheetConditions([{ id: "dazed" }], [])).toEqual([
      { id: "dazed", name: "dazed", level: null, impliedBy: [] },
    ]);
  });

  it("is empty for a character under nothing, or without a token here", () => {
    expect(sheetConditions(undefined, declared)).toEqual([]);
    expect(sheetConditions([], declared)).toEqual([]);
  });
});
