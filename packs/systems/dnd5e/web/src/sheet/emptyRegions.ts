/**
 * Spec 120 FR-013: which regions of the 5e sheet hold nothing, so view mode
 * can leave them out and name them in one line instead. Identity, ability
 * scores, combat and skills always hold something (a blank sheet reads its
 * defaults), so they are never empty. Edit mode shows every region: an empty
 * one is where something gets written.
 */
import type { SheetRegionKind } from "../sheet-regions";
import { readClasses, readCoins, readDefences, readPersona } from "./data";
import { stringList, str, type Json } from "./values";

export interface SheetSlots {
  traitData: Json;
  resourceData: Json;
  proficiencyData: Json;
  spellData: Json;
  /** The casting ability, stored or from the class. */
  spellAbility: string;
}

const anyText = (values: string[]) => values.some((v) => v.trim() !== "");

export function emptyRegionKinds({
  traitData,
  resourceData,
  proficiencyData,
  spellData,
  spellAbility,
}: SheetSlots): Set<SheetRegionKind> {
  const empty = new Set<SheetRegionKind>();

  const slots = (spellData.spell_slots ?? {}) as Json;
  const hasSlots = Object.values(slots).some(
    (n) => typeof n === "number" && n > 0,
  );
  if (!spellAbility && !hasSlots) empty.add("spellcasting");

  if (readClasses(traitData).length === 0) empty.add("classes");

  if (Object.values(readDefences(traitData)).every((ids) => ids.length === 0)) {
    empty.add("defences");
  }

  if (Object.values(readCoins(resourceData)).every((n) => n === 0)) {
    empty.add("coins");
  }

  if (!anyText(Object.values(readPersona(traitData)))) empty.add("persona");

  if (str(traitData.notes).trim() === "") empty.add("notes");

  if (
    stringList(traitData.traits).length === 0 &&
    stringList(traitData.feats).length === 0
  ) {
    empty.add("features");
  }

  if (
    ["armor", "weapons", "tools", "languages"].every(
      (key) => stringList(proficiencyData[key]).length === 0,
    )
  ) {
    empty.add("proficiencies");
  }

  return empty;
}
