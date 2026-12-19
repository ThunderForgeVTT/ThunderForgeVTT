import { describe, expect, it } from "vitest";
import { emptyRegionKinds } from "../../../../../../../packs/systems/dnd5e/web/src/sheet/emptyRegions.ts";

/** Spec 120 FR-013: the 5e regions view mode leaves out, and names. */
const blank = {
  traitData: {},
  resourceData: {},
  proficiencyData: {},
  spellData: {},
  spellAbility: "",
};

describe("emptyRegionKinds", () => {
  it("finds every optional region empty on a blank sheet, and never the core ones", () => {
    const empty = emptyRegionKinds(blank);
    expect([...empty].sort()).toEqual(
      [
        "classes",
        "coins",
        "defences",
        "features",
        "notes",
        "persona",
        "proficiencies",
        "spellcasting",
      ].sort(),
    );
    for (const core of ["identity", "abilities", "combat", "skills"] as const) {
      expect(empty.has(core)).toBe(false);
    }
  });

  it("keeps a region that holds something", () => {
    const empty = emptyRegionKinds({
      traitData: {
        notes: "Wanted in Waterdeep.",
        backstory: "  ",
        bonds: "Her sister",
        feats: ["Lucky"],
        resistances: ["fire"],
        classes: [{ name: "Fighter", level: 3, hit_die: "d10" }],
      },
      resourceData: { coins: { gp: 12 } },
      proficiencyData: { languages: ["Common"] },
      spellData: {},
      spellAbility: "",
    });
    for (const kept of [
      "notes",
      "persona",
      "features",
      "defences",
      "coins",
      "proficiencies",
    ] as const) {
      expect(empty.has(kept)).toBe(false);
    }
    expect(empty.has("spellcasting")).toBe(true);
  });

  it("keeps spellcasting for a caster, or for slots alone", () => {
    expect(
      emptyRegionKinds({ ...blank, spellAbility: "wisdom" }).has(
        "spellcasting",
      ),
    ).toBe(false);
    expect(
      emptyRegionKinds({
        ...blank,
        spellData: { spell_slots: { "1": 2 } },
      }).has("spellcasting"),
    ).toBe(false);
  });

  it("treats whitespace-only text as nothing written", () => {
    expect(
      emptyRegionKinds({ ...blank, traitData: { notes: "   \n" } }).has(
        "notes",
      ),
    ).toBe(true);
  });
});
