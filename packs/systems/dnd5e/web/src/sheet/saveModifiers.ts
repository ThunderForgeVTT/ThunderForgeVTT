/**
 * Spec 119 FR-033: standing modifiers to saving throws, as a sheet import
 * reads them ("Advantage on CON saving throws that you make to maintain
 * Concentration."). Shown beside the saves in plain words. Rolling a save
 * does not apply them.
 */

import { DND5E_ABILITIES } from "../sheet-regions";

type Json = Record<string, unknown>;

export interface SaveModifier {
  mode: "advantage" | "disadvantage" | "bonus";
  /** A pack ability id ("constitution"), or "all". */
  ability: string;
  amount?: number;
  condition: string;
}

const MODES = new Set(["advantage", "disadvantage", "bonus"]);

/** The modifiers stored in `proficiency_data`; anything malformed is skipped. */
export function readSaveModifiers(proficiencyData: Json): SaveModifier[] {
  const list = proficiencyData.saving_throw_modifiers;
  if (!Array.isArray(list)) return [];
  return list.flatMap((entry): SaveModifier[] => {
    if (typeof entry !== "object" || entry === null) return [];
    const { mode, ability, amount, condition } = entry as Json;
    if (typeof mode !== "string" || !MODES.has(mode)) return [];
    if (typeof ability !== "string") return [];
    if (mode === "bonus" && typeof amount !== "number") return [];
    return [
      {
        mode: mode as SaveModifier["mode"],
        ability,
        ...(typeof amount === "number" ? { amount } : {}),
        condition: typeof condition === "string" ? condition.trim() : "",
      },
    ];
  });
}

/** "Advantage on Constitution saves to maintain Concentration". */
export function saveModifierText(modifier: SaveModifier): string {
  const which =
    modifier.ability === "all"
      ? "all"
      : (DND5E_ABILITIES.find((a) => a.id === modifier.ability)?.label ??
        modifier.ability);
  const signed =
    modifier.amount !== undefined && modifier.amount >= 0
      ? `+${modifier.amount}`
      : `${modifier.amount}`;
  const head =
    modifier.mode === "bonus"
      ? `${signed} to ${which} saves`
      : `${modifier.mode === "advantage" ? "Advantage" : "Disadvantage"} on ${which} saves`;
  return modifier.condition ? `${head} ${modifier.condition}` : head;
}
