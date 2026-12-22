import { describe, expect, it } from "vitest";
import { describeRulesFacet } from "../../rules/facetLabels";

/**
 * Spec 126 T031: a roll changed by a condition, or made critical, says why in
 * words, with the condition named as the system names it.
 */
const labels: Record<string, string> = {
  prone: "Prone",
  poisoned: "Poisoned",
  paralyzed: "Paralyzed",
  exhaustion: "Exhaustion",
};
const labelOf = (id: string) => labels[id];

describe("describeRulesFacet", () => {
  it("names the condition behind advantage and disadvantage", () => {
    expect(describeRulesFacet("condition:prone:advantage", labelOf)).toBe(
      "advantage: prone",
    );
    expect(describeRulesFacet("condition:poisoned:disadvantage", labelOf)).toBe(
      "disadvantage: poisoned",
    );
  });

  it("says whose condition it is on an attack (US1's independent test)", () => {
    expect(
      describeRulesFacet("condition:prone:advantage:target", labelOf),
    ).toBe("advantage: target is prone");
    expect(
      describeRulesFacet("condition:poisoned:disadvantage:attacker", labelOf),
    ).toBe("disadvantage: attacker is poisoned");
    expect(
      describeRulesFacet("condition:exhaustion:penalty:attacker", labelOf),
    ).toBe("penalty: attacker's exhaustion");
    expect(describeRulesFacet("condition:prone:advantage:nobody")).toBeNull();
  });

  it("names a condition's critical, failure and penalty", () => {
    expect(describeRulesFacet("condition:paralyzed:crit_on_hit", labelOf)).toBe(
      "critical: paralyzed",
    );
    expect(describeRulesFacet("condition:paralyzed:auto_fail", labelOf)).toBe(
      "automatic failure: paralyzed",
    );
    expect(describeRulesFacet("condition:exhaustion:penalty", labelOf)).toBe(
      "penalty: exhaustion",
    );
  });

  it("falls back to the condition's id when the system has no label", () => {
    expect(describeRulesFacet("condition:bogged_down:disadvantage")).toBe(
      "disadvantage: bogged down",
    );
  });

  it("says why a hit is critical", () => {
    expect(describeRulesFacet("critical:natural:20")).toBe(
      "critical: natural 20",
    );
    expect(describeRulesFacet("critical:range:19:actor")).toBe(
      "critical: natural 19 (range 19–20)",
    );
    expect(describeRulesFacet("critical:range:18:ability")).toBe(
      "critical: natural 18 (range 18–20, from the ability)",
    );
  });

  it("says how critical damage was rolled", () => {
    expect(describeRulesFacet("critical_damage:roll_dice_twice")).toBe(
      "critical damage: dice rolled twice",
    );
    expect(describeRulesFacet("critical_damage:double_total")).toBe(
      "critical damage: doubled total",
    );
  });

  it("leaves other facets alone", () => {
    expect(describeRulesFacet("advantage")).toBeNull();
    expect(describeRulesFacet("halfling_luck")).toBeNull();
    expect(describeRulesFacet("condition:prone")).toBeNull();
  });
});
