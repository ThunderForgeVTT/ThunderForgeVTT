// Spec 046: attacks, offers and auto-apply
// (crates/thunderforge-server/src/graphql/mutations_attacks.rs, queries/attacks.rs).
//
// The server rolls, judges and redacts. Nothing here computes a result, a hit
// or a name: every answer is the server's, built for the person asking.

import { postGraphQL } from "@/api/graphqlClient";
import type { CombatRecord } from "@/types/combat";
import type { RollFacetRecord } from "@/types/roll";
import type {
  ActionCost,
  AttackFields,
  AttackInput,
  AttackPreviewRecord,
  AttackRecord,
  OfferRecord,
} from "@/types/attack";

const ROLL_FIELDS = `
  formula
  dice { sidesKind numericSides rolls kept finalValue }
  resultKind
  resultValue
`;

const OFFER_FIELDS = `
  id
  sceneId
  attackId
  kind
  offerKind
  amount
  rolledAmount
  parts { damageType rolled applied reasons }
  conditionId
  level
  saveId
  effectId
  target { tokenId label }
  status
  resolvedBy
  resolvedOnBehalf
  mayResolve
  createdAt
`;

const ATTACK_FIELDS = `
  id
  sceneId
  attacker { tokenId label }
  target { tokenId label }
  abilityName
  toHit { ${ROLL_FIELDS} }
  damage { ${ROLL_FIELDS} }
  defence
  outcome
  distance
  flags
  actionCost
  offer { ${OFFER_FIELDS} }
  multiattackOf
  rerollOf
  createdAt
`;

/** An ability the Game Master may act with from the tracker. */
export interface TrackerAbilityRecord {
  id: string;
  name: string;
  actionCost: ActionCost;
  legendaryCost: number;
  effects: { effectType: string; formula: string }[];
}

/**
 * The world's abilities with what they cost as an attack, for the tracker's
 * legendary and lair actions (spec 046 US6). A Game Master may use any of
 * them; which are attacks is the caller's to filter (an attack roll).
 */
export function getTrackerAbilities(
  worldId: string,
): Promise<TrackerAbilityRecord[]> {
  return postGraphQL<{ worldAbilities: TrackerAbilityRecord[] }>(
    `
      query TrackerAbilities($worldId: UUID!) {
        worldAbilities(worldId: $worldId) {
          id
          name
          actionCost
          legendaryCost
          effects { effectType formula }
        }
      }
    `,
    { worldId },
  ).then((data) => data.worldAbilities);
}

/** Make an attack. Several for a multiattack. */
export function makeAttack(input: AttackInput): Promise<AttackRecord[]> {
  return postGraphQL<{ makeAttack: AttackRecord[] }>(
    `
      mutation MakeAttack($input: AttackInput!) {
        makeAttack(input: $input) {
          ${ATTACK_FIELDS}
        }
      }
    `,
    { input },
  ).then((data) => data.makeAttack);
}

/** The warning before rolling (FR-033). Refuses nothing, writes nothing. */
export function previewAttack(
  input: AttackInput,
): Promise<AttackPreviewRecord> {
  return postGraphQL<{ previewAttack: AttackPreviewRecord }>(
    `
      query PreviewAttack($input: AttackInput!) {
        previewAttack(input: $input) {
          distance
          flags
          turn { allowed activeLabel }
          reach
          rangeNormal
          rangeLong
          unit
        }
      }
    `,
    { input },
  ).then((data) => data.previewAttack);
}

/** One attack, as this viewer may see it. */
export function getAttack(id: string): Promise<AttackRecord | null> {
  return postGraphQL<{ attack: AttackRecord | null }>(
    `
      query Attack($id: UUID!) {
        attack(id: $id) {
          ${ATTACK_FIELDS}
        }
      }
    `,
    { id },
  ).then((data) => data.attack);
}

/** A scene's attacks, newest first, fifty a page. */
export function getSceneAttacks(
  sceneId: string,
  before?: string | null,
): Promise<AttackRecord[]> {
  return postGraphQL<{ sceneAttacks: AttackRecord[] }>(
    `
      query SceneAttacks($sceneId: UUID!, $before: UUID) {
        sceneAttacks(sceneId: $sceneId, before: $before) {
          ${ATTACK_FIELDS}
        }
      }
    `,
    { sceneId, before: before ?? null },
  ).then((data) => data.sceneAttacks);
}

/** The caller's pending offers; every one in the world for a Game Master. */
export function getPendingOffers(worldId: string): Promise<OfferRecord[]> {
  return postGraphQL<{ pendingOffers: OfferRecord[] }>(
    `
      query PendingOffers($worldId: UUID!) {
        pendingOffers(worldId: $worldId) {
          ${OFFER_FIELDS}
        }
      }
    `,
    { worldId },
  ).then((data) => data.pendingOffers);
}

/** Take or decline an offer, once. */
export function resolveOffer(
  offerId: string,
  take: boolean,
): Promise<OfferRecord> {
  return postGraphQL<{ resolveOffer: OfferRecord }>(
    `
      mutation ResolveOffer($offerId: UUID!, $take: Boolean!) {
        resolveOffer(offerId: $offerId, take: $take) {
          ${OFFER_FIELDS}
        }
      }
    `,
    { offerId, take },
  ).then((data) => data.resolveOffer);
}

/** Game Master only: the world's auto-apply default for their NPCs. */
export function updateWorldAutoApplyNpcDamage(
  worldId: string,
  enabled: boolean,
): Promise<boolean> {
  return postGraphQL<{
    updateWorldAutoApplyNpcDamage: { autoApplyNpcDamage: boolean };
  }>(
    `
      mutation UpdateWorldAutoApplyNpcDamage(
        $input: UpdateWorldAutoApplyNpcDamageInput!
      ) {
        updateWorldAutoApplyNpcDamage(input: $input) {
          autoApplyNpcDamage
        }
      }
    `,
    { input: { worldId, enabled } },
  ).then((data) => data.updateWorldAutoApplyNpcDamage.autoApplyNpcDamage);
}

/** Game Master only: whether a world applies hits on its NPCs by default. */
export function getWorldAutoApplyNpcDamage(worldId: string): Promise<boolean> {
  return postGraphQL<{ world: { autoApplyNpcDamage: boolean } | null }>(
    `
      query WorldAutoApply($id: UUID!) {
        world(id: $id) {
          autoApplyNpcDamage
        }
      }
    `,
    { id: worldId },
  ).then((data) => data.world?.autoApplyNpcDamage ?? false);
}

/**
 * Game Master only: this encounter's override. `null` returns it to the
 * world's setting.
 */
export function setCombatAutoApply(
  combatId: string,
  enabled: boolean | null,
): Promise<Pick<CombatRecord, "id"> & AutoApplyState> {
  return postGraphQL<{
    setCombatAutoApply: Pick<CombatRecord, "id"> & AutoApplyState;
  }>(
    `
      mutation SetCombatAutoApply($combatId: UUID!, $enabled: Boolean) {
        setCombatAutoApply(combatId: $combatId, enabled: $enabled) {
          id
          autoApply
          effectiveAutoApply
        }
      }
    `,
    { combatId, enabled },
  ).then((data) => data.setCombatAutoApply);
}

export interface AutoApplyState {
  autoApply: boolean | null;
  effectiveAutoApply: boolean;
}

/** What an ability is as an attack. Editor on the ability. */
export function setAbilityAttack(
  abilityId: string,
  attack: AttackFields,
): Promise<boolean> {
  return postGraphQL<{ setAbilityAttack: boolean }>(
    `
      mutation SetAbilityAttack($abilityId: UUID!, $attack: AttackFieldsInput!) {
        setAbilityAttack(abilityId: $abilityId, attack: $attack)
      }
    `,
    { abilityId, attack },
  ).then((data) => data.setAbilityAttack);
}

/** What an item is as an attack. Editor on the item. */
export function setItemAttack(
  itemId: string,
  attack: AttackFields,
): Promise<boolean> {
  return postGraphQL<{ setItemAttack: boolean }>(
    `
      mutation SetItemAttack($itemId: UUID!, $attack: AttackFieldsInput!) {
        setItemAttack(itemId: $itemId, attack: $attack)
      }
    `,
    { itemId, attack },
  ).then((data) => data.setItemAttack);
}

/**
 * Spec 084 research R6: the item properties the world's system declares,
 * such as 5e's Two-Handed. Empty for a system that declares none.
 */
export function getSystemItemProperties(
  worldId: string,
): Promise<RollFacetRecord[]> {
  return postGraphQL<{ systemItemProperties: RollFacetRecord[] }>(
    `
      query SystemItemProperties($worldId: UUID!) {
        systemItemProperties(worldId: $worldId) {
          id
          label
        }
      }
    `,
    { worldId },
  ).then((data) => data.systemItemProperties);
}

/** Spec 126 (O1): how a world computes a critical hit's damage. */
export type CriticalDamageMode = "ROLL_DICE_TWICE" | "DOUBLE_TOTAL";

/** The world's critical damage mode; null when its system has no criticals. */
export interface CriticalDamageSetting {
  mode: CriticalDamageMode;
  isDefault: boolean;
}

/** Any member: the world's critical damage mode. */
export function getWorldCriticalDamage(
  worldId: string,
): Promise<CriticalDamageSetting | null> {
  return postGraphQL<{
    world: { criticalDamage: CriticalDamageSetting | null } | null;
  }>(
    `
      query WorldCriticalDamage($id: UUID!) {
        world(id: $id) {
          criticalDamage {
            mode
            isDefault
          }
        }
      }
    `,
    { id: worldId },
  ).then((data) => data.world?.criticalDamage ?? null);
}

/**
 * Game Master only: the world's critical damage mode; null returns to the
 * system's default.
 */
export function updateWorldCriticalDamage(
  worldId: string,
  mode: CriticalDamageMode | null,
): Promise<CriticalDamageSetting | null> {
  return postGraphQL<{
    updateWorldCriticalDamage: {
      criticalDamage: CriticalDamageSetting | null;
    };
  }>(
    `
      mutation UpdateWorldCriticalDamage(
        $worldId: UUID!
        $mode: CriticalDamage
      ) {
        updateWorldCriticalDamage(worldId: $worldId, mode: $mode) {
          criticalDamage {
            mode
            isDefault
          }
        }
      }
    `,
    { worldId, mode },
  ).then((data) => data.updateWorldCriticalDamage.criticalDamage);
}
