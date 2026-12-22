import { describe, expect, it } from "vitest";

import source from "../../../../../../../packs/systems/dnd5e/web/src/StatBlocks.ts";
import abilities from "../../../../../../../packs/systems/dnd5e/web/src/AbilityCatalogue.ts";
import { speedsOf } from "../../../../../../../packs/systems/dnd5e/web/src/srdCreatures.ts";
import { levelOf } from "../../../../../../../packs/systems/dnd5e/web/src/srdSpells.ts";
import { loadStatBlockCatalogue } from "../systemStatBlocks";

/**
 * Spec 126 FR-036: a pack's generated creatures and spells, as the bestiary
 * and the abilities compendium receive them, checked against a real pack.
 */
describe("the SRD catalogues a pack ships", () => {
  it("writes a generated creature's numbers and traits, and no guess", async () => {
    const catalogue = (await loadStatBlockCatalogue("dnd5e"))!;
    const fire = catalogue.creatures.find((c) => c.name === "Fire Elemental")!;
    expect(fire.descriptor).toBe("Large Elemental");
    expect(fire.summary).toBe("AC 13, 93 hit points, CR 5");
    const plan = catalogue.plan(fire.id, {
      ability_data: { strength: 10 },
      trait_data: { notes: "kept" },
    })!;
    expect(plan.attacks).toEqual([]);
    // The six scores as printed (STR 10 … CHA 7), and the armour class.
    expect(plan.slots.ability_data).toEqual({
      strength: 10,
      dexterity: 17,
      constitution: 16,
      intelligence: 6,
      wisdom: 10,
      charisma: 7,
      armor_class: 13,
    });
    expect(plan.slots.resource_data).toMatchObject({
      max_hp: 93,
      current_hp: 93,
      hit_dice: "11d10+33",
    });
    expect(plan.slots.trait_data).toMatchObject({
      notes: "kept",
      challenge: "5",
      size: "large",
      creature_type: "elemental",
      speed_walk: 50,
      resistances: ["bludgeoning", "piercing", "slashing"],
      immunities: ["fire", "poison"],
    });
    expect(plan.slots.trait_data?.condition_immunities).toContain("poisoned");
  });

  it("writes no ability scores where the book's text lost one", async () => {
    // The Raven's DEX prints as "DEX +2 +2": the score itself is not in the
    // text, and a modifier does not say which of two scores it came from.
    const catalogue = (await loadStatBlockCatalogue("dnd5e"))!;
    const raven = catalogue.creatures.find((c) => c.name === "Raven")!;
    const plan = catalogue.plan(raven.id, null)!;
    expect(plan.slots.ability_data).toBeUndefined();
    expect(plan.slots.resource_data).toMatchObject({ max_hp: 2 });
  });

  it("puts a curated block's traits on the sheet too", () => {
    const skeleton = source.blocks.find((b) => b.name === "Skeleton")!;
    const plan = source.plan(skeleton.id, null)!;
    expect(plan.slots.trait_data).toMatchObject({
      vulnerabilities: ["bludgeoning"],
      immunities: ["poison"],
      condition_immunities: ["exhaustion", "poisoned"],
    });
  });

  it("reads speeds and spell levels as printed", () => {
    expect(speedsOf("30 ft., Fly 60 ft. (hover), Swim 30 ft.")).toEqual({
      speed_walk: 30,
      speed_fly: 60,
      speed_swim: 30,
    });
    expect(levelOf("Level 3 Evocation (Sorcerer, Wizard)")).toBe(3);
    expect(levelOf("Evocation Cantrip (Sorcerer, Wizard)")).toBe(0);
    expect(levelOf("You touch a creature.")).toBeNull();
  });

  it("offers each spell with its rules, under the attribution", async () => {
    const catalogue = await abilities.load();
    expect(catalogue.attribution).toContain("Wizards of the Coast LLC");
    const fireball = catalogue.abilities.find((a) => a.name === "Fireball")!;
    expect(fireball).toMatchObject({ classification: "spell", grade: 3 });
    expect(fireball.description).toContain("Range: 150 feet");
    expect(fireball.rules).toMatchObject({ save: { ability: "dexterity" } });
  });
});
