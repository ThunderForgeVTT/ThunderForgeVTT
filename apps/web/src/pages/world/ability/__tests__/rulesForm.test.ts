import { describe, expect, it } from "vitest";
import { formOfRules, rulesOfForm } from "../rulesForm";

describe("rulesForm", () => {
  it("round-trips a save with a repeat, concentration and a duration", () => {
    const block = {
      save: {
        ability: "wisdom",
        dc: { from: "caster" },
        onFail: { damage: "none", conditions: ["paralyzed"] },
        onSuccess: { damage: "none", conditions: [] },
      },
      repeat: { at: "end_of_turn", ends: "condition" },
      concentration: true,
      duration: { minutes: 1 },
    };
    expect(rulesOfForm(formOfRules(block), block)).toEqual(block);
  });

  it("keeps what the form does not show, and a ruling", () => {
    const block = {
      parts: [{ text: "a 20-foot sphere", missingKind: "area" }],
      save: {
        ability: "dexterity",
        dc: { fixed: 15 },
        onFail: { damage: "full", conditions: [], ruling: "see the text" },
        onSuccess: { damage: "half", conditions: [] },
      },
    };
    expect(rulesOfForm(formOfRules(block), block)).toEqual(block);
  });

  it("is null when the form says nothing", () => {
    expect(rulesOfForm(formOfRules(null), null)).toBeNull();
  });

  it("writes a widened critical range with its source", () => {
    const form = {
      ...formOfRules(null),
      criticalFrom: "19",
      criticalSource: "Keen",
    };
    expect(rulesOfForm(form, null)).toEqual({
      critical: { from: 19, source: "Keen" },
    });
  });
});
