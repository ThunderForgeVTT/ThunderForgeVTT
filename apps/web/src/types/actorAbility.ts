import type { AbilityClassification } from "@/types/ability";

/**
 * Spec 025 (T053): one ability an actor knows.
 *
 * `abilityId`/`classification` are null when the source ability was deleted —
 * the entry survives as a tombstone so it can render "Fireball (deleted
 * ability)" rather than vanishing (FR-023). `abilityName` is a server-side
 * snapshot and is always present.
 *
 * A non-DM never receives an entry for a GM-only ability: those are filtered
 * server-side (FR-024b), silently, so the client has no filtering to do.
 */
export type ActorAbilityEntryRecord = {
  id: string;
  actorId: string;
  abilityId: string | null;
  abilityName: string;
  classification: AbilityClassification | null;
  gmOnly: boolean;
  /** Spec 119: what the character chose for the feature. */
  choice?: string | null;
  /**
   * Spec 122: the feature as this character's sheet prints it, where that is
   * the character's own (its choices' text, its computed numbers). Shown in
   * place of the ability's shared text.
   */
  details?: string | null;
  /**
   * Spec 122: the character's own to-hit and damage, from its sheet. For this
   * actor they replace the ability's `ATTACK_ROLL` and `DAMAGE` effects, as
   * the server's attack does.
   */
  attackEffects?: { effectType: string; formula: string }[];
};
