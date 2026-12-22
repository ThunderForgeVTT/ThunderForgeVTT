/**
 * Spec 126 FR-036: every creature of the System Reference Document 5.2.1,
 * as `srd-creatures.json` holds them, generated from the PDF by
 * `scripts/srd/generate.mjs` and never edited by hand.
 *
 * Loaded by `StatBlocks.ts`'s `catalogue()` through a dynamic import, so the
 * file (a megabyte of creatures) is its own chunk, fetched when a picker
 * opens and never with the page.
 *
 * # What a generated creature writes
 *
 * What the reader read from the printed block, and nothing it guessed:
 *
 * | Printed                         | Stored                                       |
 * |---------------------------------|----------------------------------------------|
 * | STR 10 … CHA 7, all six printed | `ability_data.strength` … `charisma`         |
 * | AC 13                           | `ability_data.armor_class`, beside the scores |
 * | HP 93 (11d10 + 33)              | `resource_data.max_hp`, `current_hp`; `hit_dice` |
 * | CR 5 (XP 1,800; PB +3)          | `trait_data.challenge` = `"5"`               |
 * | Large Elemental                 | `trait_data.size`, `creature_type`           |
 * | Speed 50 ft., Fly 30 ft.        | `trait_data.speed_walk`, `speed_fly`, …      |
 * | Resistances, Immunities, …      | `trait_data.resistances`, `vulnerabilities`, `immunities`, `condition_immunities` |
 * | everything else                 | `trait_data.traits`: the printed text, for the Game Master |
 *
 * A sheet's ability data needs all six scores, so a creature whose text
 * lost one (17 of them: `DEX +2 +2`) writes no ability data at all, armour
 * class included, unless the actor already has scores to put it beside.
 * Attacks are not read from the block yet: they stay text a Game Master
 * reads. A curated block in `stat-blocks.json` is always
 * preferred where one exists.
 */

import type {
  StatBlockCatalogue,
  StatBlockCatalogueEntry,
  StatBlockSlots,
} from "@thunderforge/host";
import file from "../../srd-creatures.json";

/** One creature, as `srd-creatures.json` has it. */
export interface SrdCreature {
  name: string;
  page: number;
  armorClass: string | null;
  hitPoints: string | null;
  speed: string | null;
  challenge: string | null;
  resistances: string[];
  vulnerabilities: string[];
  immunities: string[];
  conditionImmunities: string[];
  unreadTraits?: string[];
  /** All six, as printed; absent when the text lost one. */
  abilityScores?: Record<string, number>;
  text: string;
}

export const SRD_CREATURES = file.creatures as unknown as SrdCreature[];

const SIZES = ["tiny", "small", "medium", "large", "huge", "gargantuan"];

/** `srd-fire-elemental`: an id that stays put when the file is regenerated. */
export function idOf(name: string): string {
  return `srd-${name
    .toLowerCase()
    .normalize("NFKD")
    .replace(/[^a-z0-9]+/g, "-")
    .replace(/^-|-$/g, "")}`;
}

function leadingNumber(text: string | null): number | null {
  const match = /^\s*(\d+)/.exec(text ?? "");
  return match ? Number(match[1]) : null;
}

/** `Large Elemental`, from the line the block opens with. */
export function descriptorOf(creature: SrdCreature): string {
  const line = creature.text.split(",")[0] ?? "";
  const words = line.trim().split(/\s+/);
  return SIZES.includes(words[0]?.toLowerCase() ?? "")
    ? words.slice(0, 2).join(" ")
    : "Medium creature";
}

/** `{ speed_walk: 50, speed_fly: 30 }` from `50 ft., Fly 30 ft. (hover)`. */
export function speedsOf(speed: string | null): Record<string, number> {
  const speeds: Record<string, number> = {};
  for (const part of (speed ?? "").split(",")) {
    const match = /^\s*(?:(walk|fly|swim|climb|burrow)\s+)?(\d+)\s*ft/i.exec(
      part,
    );
    if (match) {
      speeds[`speed_${(match[1] ?? "walk").toLowerCase()}`] = Number(match[2]);
    }
  }
  return speeds;
}

function summaryOf(creature: SrdCreature): string {
  const challenge = /^\s*([\d/]+)/.exec(creature.challenge ?? "")?.[1];
  return [
    creature.armorClass ? `AC ${leadingNumber(creature.armorClass)}` : null,
    creature.hitPoints
      ? `${leadingNumber(creature.hitPoints)} hit points`
      : null,
    challenge ? `CR ${challenge}` : null,
  ]
    .filter(Boolean)
    .join(", ");
}

/** The slots a generated creature writes, over what the actor has. */
export function slotsFor(
  creature: SrdCreature,
  current: StatBlockSlots | null,
): StatBlockSlots {
  const ac = leadingNumber(creature.armorClass);
  const hp = leadingNumber(creature.hitPoints);
  const dice = /\(([^)]+)\)/
    .exec(creature.hitPoints ?? "")?.[1]
    ?.replace(/\s+/g, "");
  const challenge = /^\s*([\d/]+)/.exec(creature.challenge ?? "")?.[1];
  const [size, type] = descriptorOf(creature).toLowerCase().split(" ");
  const scores = creature.abilityScores ?? null;
  const abilities =
    scores || current?.ability_data
      ? {
          ability_data: {
            ...(current?.ability_data ?? {}),
            ...(scores ?? {}),
            ...(ac === null ? {} : { armor_class: ac }),
          },
        }
      : {};
  return {
    ...abilities,
    resource_data: {
      ...(current?.resource_data ?? {}),
      ...(hp === null ? {} : { max_hp: hp, current_hp: hp, temporary_hp: 0 }),
      ...(dice ? { hit_dice: dice } : {}),
    },
    trait_data: {
      ...(current?.trait_data ?? {}),
      ...(challenge ? { challenge } : {}),
      ...(size && SIZES.includes(size) ? { size } : {}),
      ...(type ? { creature_type: type } : {}),
      ...speedsOf(creature.speed),
      resistances: creature.resistances,
      vulnerabilities: creature.vulnerabilities,
      immunities: creature.immunities,
      condition_immunities: creature.conditionImmunities,
      traits: [`SRD 5.2.1, p. ${creature.page}: ${creature.text}`],
    },
  };
}

const entries: StatBlockCatalogueEntry[] = SRD_CREATURES.map((creature) => ({
  id: idOf(creature.name),
  name: creature.name,
  bestiary: null,
  summary: summaryOf(creature),
  descriptor: descriptorOf(creature),
}));

const catalogue: StatBlockCatalogue = {
  creatures: entries,
  plan(id, current) {
    const creature = SRD_CREATURES.find((c) => idOf(c.name) === id);
    if (!creature) return null;
    return {
      name: creature.name,
      slots: slotsFor(creature, current),
      attacks: [],
    };
  },
};

export default catalogue;
