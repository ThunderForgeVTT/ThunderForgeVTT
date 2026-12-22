import { describe, expect, it } from "vitest";
import { missingKindText, statusSummary } from "../rulesStatusText";

describe("rulesStatusText", () => {
  it("says how much runs and how many parts are left", () => {
    expect(
      statusSummary({
        status: "PARTLY",
        unexpressed: [
          { text: "difficult terrain", missingKind: "difficult_terrain" },
        ],
        markedByGm: false,
        sourcePage: 177,
      }),
    ).toBe("Runs partly — 1 part needs a ruling");
    expect(
      statusSummary({
        status: "RUNS",
        unexpressed: [],
        markedByGm: false,
        sourcePage: null,
      }),
    ).toBe("Runs");
    expect(
      statusSummary({
        status: "RULING",
        unexpressed: [],
        markedByGm: true,
        sourcePage: null,
      }),
    ).toBe("Needs a ruling (marked by the Game Master)");
  });

  it("names missing kinds in words", () => {
    expect(missingKindText("forced_movement")).toBe("forced movement");
    expect(missingKindText("a_new_kind")).toBe("a new kind");
    expect(missingKindText(null)).toBe("a Game Master's note");
  });
});
