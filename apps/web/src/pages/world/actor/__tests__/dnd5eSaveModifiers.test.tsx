import { renderToStaticMarkup } from "react-dom/server";
import { describe, expect, it } from "vitest";

import AbilitiesSection from "../../../../../../../packs/systems/dnd5e/web/src/sheet/AbilitiesSection.tsx";
import {
  readSaveModifiers,
  saveModifierText,
} from "../../../../../../../packs/systems/dnd5e/web/src/sheet/saveModifiers.ts";

/**
 * Spec 119 FR-033: saving throw modifiers a sheet import brings are shown
 * under the saves in plain words, and nothing else reads them yet.
 */

const stored = {
  saving_throw_modifiers: [
    {
      mode: "advantage",
      ability: "constitution",
      condition: "to maintain Concentration",
    },
    { mode: "bonus", ability: "all", amount: 1, condition: "" },
    { mode: "sideways", ability: "wisdom" },
    "not a modifier",
  ],
};

describe("saving throw modifiers", () => {
  it("reads what is stored and skips what it cannot read", () => {
    expect(readSaveModifiers(stored)).toEqual([
      {
        mode: "advantage",
        ability: "constitution",
        condition: "to maintain Concentration",
      },
      { mode: "bonus", ability: "all", amount: 1, condition: "" },
    ]);
    expect(readSaveModifiers({})).toEqual([]);
  });

  it("says each one in plain words", () => {
    const [advantage, bonus] = readSaveModifiers(stored);
    expect(saveModifierText(advantage)).toBe(
      "Advantage on Constitution saves to maintain Concentration",
    );
    expect(saveModifierText(bonus)).toBe("+1 to all saves");
    expect(
      saveModifierText({
        mode: "disadvantage",
        ability: "wisdom",
        condition: "",
      }),
    ).toBe("Disadvantage on Wisdom saves");
  });

  it("shows them under the saves, one line each, and nothing when none", () => {
    const props = {
      canEdit: false,
      isPending: false,
      scores: {
        strength: 8,
        dexterity: 14,
        constitution: 16,
        intelligence: 20,
        wisdom: 10,
        charisma: 12,
      },
      mod: () => 0,
      proficiencyBonus: 4,
      saveProficiencies: [],
      handleScoreChange: async () => {},
      writeProficiencies: async () => {},
    };
    const html = renderToStaticMarkup(
      <AbilitiesSection {...props} saveModifiers={readSaveModifiers(stored)} />,
    );
    expect(html).toContain('data-testid="dnd5e-save-modifiers"');
    expect(html).toContain(
      "<li>Advantage on Constitution saves to maintain Concentration</li>",
    );
    expect(html).toContain("<li>+1 to all saves</li>");
    expect(renderToStaticMarkup(<AbilitiesSection {...props} />)).not.toContain(
      "dnd5e-save-modifiers",
    );
  });
});
