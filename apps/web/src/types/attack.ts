// Spec 046: TS mirrors of contracts/fight.md's attack and offer shapes.
//
// Everything here arrives already built for this viewer. A party the server
// redacted is `{ tokenId: null, label: "Unknown" }`, and this client must not
// try to recover it from anywhere else — the point of redaction is that it
// has nothing to recover it from.

import type { HitPointChange } from "@/types/combat";
import type { Advantage, RollResolutionRecord } from "@/types/roll";

export type ActionCost =
  | "ACTION"
  | "BONUS_ACTION"
  | "REACTION"
  | "LEGENDARY"
  | "FREE";

/** Spec 126: `CRITICAL` is a hit that is a critical hit; its to-hit facets say why. */
export type AttackOutcome =
  | "HIT"
  | "CRITICAL"
  | "MISS"
  | "NO_DEFENCE"
  | "NO_TARGET";

export type AttackFlag =
  | "OUT_OF_REACH"
  | "LONG_RANGE"
  | "BEYOND_RANGE"
  | "NO_LINE_OF_SIGHT"
  | "NO_REACH_DECLARED"
  | "OVERSPENT"
  | "LEGENDARY_ON_OWN_TURN"
  // Spec 126 FR-003: what the attacker's conditions forbid, flagged.
  | "CONDITION_FORBIDS_ACTION"
  | "CONDITION_FORBIDS_BONUS_ACTION"
  | "CONDITION_FORBIDS_REACTION"
  // Spec 126 R11: how a distance-bound condition effect was decided.
  | "DISTANCE_DECLARED"
  | "DISTANCE_UNKNOWN";

export type OfferStatus = "PENDING" | "TAKEN" | "DECLINED" | "APPLIED";

/** One side of an attack. `tokenId` null and `label` "Unknown" when redacted. */
export interface AttackPartyRecord {
  tokenId: string | null;
  label: string;
}

/** Spec 126: what taking an offer does. */
export type OfferKind =
  | "DAMAGE"
  | "HEALING"
  | "CONDITION"
  | "CONDITION_END"
  | "EFFECT_END";

/** Spec 126 US3: one typed part of an offer's damage. */
export interface OfferPartRecord {
  damageType: string | null;
  rolled: number;
  applied: number;
  /** `immune:fire`, `resistant:slashing`, `vulnerable:fire`,
   * `resistant_all:petrified`, `half_on_success`, `untyped`. */
  reasons: string[];
}

export interface OfferRecord {
  id: string;
  sceneId: string;
  attackId: string | null;
  kind: HitPointChange;
  /** Spec 126; absent on reads that do not ask for it. */
  offerKind?: OfferKind;
  amount: number;
  /** Spec 126: damage as rolled, before a save halved it. */
  rolledAmount?: number | null;
  /** Spec 126: the condition a condition offer puts on or ends. */
  conditionId?: string | null;
  /** Spec 126 US3: each typed part, as rolled and as the target's traits
   * left it, with why. */
  parts?: OfferPartRecord[] | null;
  level?: number | null;
  saveId?: string | null;
  effectId?: string | null;
  target: AttackPartyRecord;
  status: OfferStatus;
  /** A name, or "Game Master" when resolved on a player's behalf. */
  resolvedBy: string | null;
  resolvedOnBehalf: boolean;
  /** Whether this viewer may take or decline it. */
  mayResolve: boolean;
  createdAt: string;
}

export interface AttackRecord {
  id: string;
  sceneId: string;
  attacker: AttackPartyRecord;
  target: AttackPartyRecord | null;
  /** Null when the attacker is redacted. */
  abilityName: string | null;
  toHit: RollResolutionRecord;
  damage: RollResolutionRecord | null;
  /** Null when the target has none, or is redacted. */
  defence: number | null;
  outcome: AttackOutcome;
  distance: number | null;
  flags: AttackFlag[];
  actionCost: ActionCost;
  offer: OfferRecord | null;
  multiattackOf: string | null;
  /** Spec 084: the missed attack this one rerolled. */
  rerollOf: string | null;
  createdAt: string;
}

export interface TurnCheckRecord {
  allowed: boolean;
  activeLabel: string | null;
}

export interface AttackPreviewRecord {
  distance: number | null;
  flags: AttackFlag[];
  turn: TurnCheckRecord;
  /** The attack's reach and ranges, in `unit` (spec 046 T080). */
  reach: number | null;
  rangeNormal: number | null;
  rangeLong: number | null;
  /** "ft"; empty when nothing was measured. */
  unit: string;
}

/** Exactly one of `attackerTokenId` and `lairCombatantId`. */
export interface AttackInput {
  attackerTokenId?: string | null;
  /** A lair acting on its count (spec 046 US6). Game Master only. */
  lairCombatantId?: string | null;
  abilityId?: string | null;
  itemId?: string | null;
  targetTokenId?: string | null;
  targets?: string[] | null;
  actionCost?: ActionCost | null;
  /** Spec 084: how the to-hit d20 is rolled; Normal when left out. */
  advantage?: Advantage | null;
  /**
   * Spec 126 R11: with nothing measured on the board, whether the target is
   * within the distance a condition's effect names. Null: unknown.
   */
  declaredWithinFeet?: boolean | null;
}

/** What an ability or item is as an attack (research R2). */
export interface AttackFields {
  reach: number | null;
  rangeNormal: number | null;
  rangeLong: number | null;
  needsLineOfSight: boolean;
  actionCost: ActionCost;
  legendaryCost: number;
  multiattack: string[];
  /**
   * Spec 084 research R6: an item's properties (`two_handed`), from the ids
   * its system declares. Only an item has them; absent for an ability.
   */
  properties?: string[];
}
