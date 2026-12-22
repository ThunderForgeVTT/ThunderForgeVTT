import type {
  ActiveEffectRecord,
  EffectEndedReason,
  SaveRecord,
} from "@/api/saves";
import { conditionName } from "../OfferPrompt/offerText";

/** `wisdom` → `Wisdom`. */
export function abilityName(ability: string): string {
  return ability.charAt(0).toUpperCase() + ability.slice(1);
}

/** One save as a line: "Bandit · Wisdom 7 vs DC 25 · failed". */
export function saveText(save: SaveRecord): string {
  const check = `${abilityName(save.ability)} save`;
  switch (save.status) {
    case "AWAITING_ROLL":
      return `${check}, DC ${save.dc}: waiting for its roll`;
    case "NEEDS_MODIFIER":
      return `${check}, DC ${save.dc}: waiting for its modifier`;
    case "NOT_ROLLED":
      return `${check}, DC ${save.dc}: not rolled (its effect ended)`;
    case "AUTO_FAILED":
      return `${check}, DC ${save.dc}: failed without a roll`;
    default: {
      const result = save.outcome === "SUCCESS" ? "succeeded" : "failed";
      return `${check} ${save.total ?? "?"} vs DC ${save.dc}: ${result}`;
    }
  }
}

/** Why it was rolled and judged as it was, in words. */
export function reasonText(reason: string): string {
  const [kind, id, effect] = reason.split(":");
  if (kind === "immune_condition")
    return `not offered: immune to ${conditionName(id).toLowerCase()}`;
  if (kind === "condition") {
    const name = conditionName(id);
    if (effect === "auto_fail") return `${name}: fails automatically`;
    if (effect === "advantage") return `${name}: advantage`;
    if (effect === "disadvantage") return `${name}: disadvantage`;
    return name;
  }
  if (kind === "standing") {
    if (id === "bonus") return `standing bonus +${effect}`;
    return `standing ${id}`;
  }
  return reason;
}

const ENDED: Record<EffectEndedReason, string> = {
  DURATION: "its duration ran out",
  CONCENTRATION_LOST: "concentration was lost",
  CONCENTRATION_REPLACED: "its caster concentrated on something else",
  INCAPACITATED: "its caster was incapacitated",
  BY_PERSON: "ended by hand",
  SAVED: "every creature saved",
};

/** "Bandit's Roar ended (its duration ran out)". */
export function effectEndedText(effect: ActiveEffectRecord): string {
  const why = effect.endedReason ? ENDED[effect.endedReason] : "ended";
  return `${effect.name} ended (${why})`;
}
