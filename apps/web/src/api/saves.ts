// Spec 126 US2: saving throws, the effects they start, and an entry's rules
// (crates/thunderforge-server/src/graphql/mutations_saves.rs).
//
// The server rolls, judges and redacts. Nothing here decides a save: every
// answer is the server's, built for the person asking.

import { postGraphQL } from "@/api/graphqlClient";
import type { OfferRecord } from "@/types/attack";

export type SaveStatus =
  | "ROLLED"
  | "AWAITING_ROLL"
  | "NEEDS_MODIFIER"
  | "AUTO_FAILED"
  | "NOT_ROLLED";
export type SaveOutcome = "SUCCESS" | "FAILURE";
export type SaveCause =
  | "ABILITY"
  | "ITEM"
  | "AD_HOC"
  | "REPEAT"
  | "CONCENTRATION";
export type SaveVisibility = "EVERYONE" | "GM_EYES" | "GM_ONLY";
export type SaveDamage = "FULL" | "HALF" | "NONE";

export interface SaveRecord {
  id: string;
  sceneId: string;
  actionId: string;
  effectId: string | null;
  cause: SaveCause;
  sourceName: string;
  target: { tokenId: string | null; label: string };
  ability: string;
  dc: number;
  total: number | null;
  status: SaveStatus;
  outcome: SaveOutcome | null;
  reasons: string[];
  reminders: string[];
  ruling: string | null;
  visibility: SaveVisibility;
  mayRoll: boolean;
  mayAnswer: boolean;
  createdAt: string;
}

export type EffectEndedReason =
  | "DURATION"
  | "CONCENTRATION_LOST"
  | "CONCENTRATION_REPLACED"
  | "INCAPACITATED"
  | "BY_PERSON"
  | "SAVED";

export interface ActiveEffectRecord {
  id: string;
  sceneId: string;
  name: string;
  caster: { tokenId: string | null; label: string } | null;
  concentration: boolean;
  active: boolean;
  endedReason: EffectEndedReason | null;
  endsRound: number | null;
  endsWallClock: string | null;
  mayEnd: boolean;
  updatedAt: string;
}

export interface SaveOutcomeInput {
  damage: SaveDamage;
  conditions: string[];
  ruling?: string | null;
}

export interface CallForSaveInput {
  worldId: string;
  sceneId: string;
  casterTokenId?: string | null;
  abilityId?: string | null;
  itemId?: string | null;
  adHoc?: {
    ability: string;
    dc: number;
    onFail: SaveOutcomeInput;
    onSuccess: SaveOutcomeInput;
  } | null;
  targetTokenIds: string[];
  visibility?: SaveVisibility | null;
}

export interface SaveActionRecord {
  id: string;
  effectId: string | null;
  saves: SaveRecord[];
  offers: OfferRecord[];
}

const SAVE_FIELDS = `
  id
  sceneId
  actionId
  effectId
  cause
  sourceName
  target { tokenId label }
  ability
  dc
  total
  status
  outcome
  reasons
  reminders
  ruling
  visibility
  mayRoll
  mayAnswer
  createdAt
`;

const OFFER_FIELDS = `
  id
  sceneId
  attackId
  kind
  offerKind
  amount
  rolledAmount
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

const EFFECT_FIELDS = `
  id
  sceneId
  name
  caster { tokenId label }
  concentration
  active
  endedReason
  endsRound
  endsWallClock
  mayEnd
  updatedAt
`;

/** Call for a save from up to twenty creatures, as one action. */
export function callForSave(
  input: CallForSaveInput,
): Promise<SaveActionRecord> {
  return postGraphQL<{ callForSave: SaveActionRecord }>(
    `
      mutation CallForSave($input: CallForSaveInput!) {
        callForSave(input: $input) {
          id
          effectId
          saves { ${SAVE_FIELDS} }
          offers { ${OFFER_FIELDS} }
        }
      }
    `,
    { input },
  ).then((data) => data.callForSave);
}

/** Roll a save that waits for its player (R7). */
export function rollSave(saveId: string): Promise<SaveRecord> {
  return postGraphQL<{ rollSave: { save: SaveRecord } }>(
    `
      mutation RollSave($saveId: UUID!) {
        rollSave(saveId: $saveId) { save { ${SAVE_FIELDS} } }
      }
    `,
    { saveId },
  ).then((data) => data.rollSave.save);
}

/** Game Master only: the modifier for a creature whose sheet has none. */
export function answerSaveModifier(
  saveId: string,
  modifier: number,
): Promise<SaveRecord> {
  return postGraphQL<{ answerSaveModifier: { save: SaveRecord } }>(
    `
      mutation AnswerSaveModifier($saveId: UUID!, $modifier: Int!) {
        answerSaveModifier(saveId: $saveId, modifier: $modifier) {
          save { ${SAVE_FIELDS} }
        }
      }
    `,
    { saveId, modifier },
  ).then((data) => data.answerSaveModifier.save);
}

/** A scene's saves, newest first, as this viewer may see them. */
export function getSceneSaves(sceneId: string): Promise<SaveRecord[]> {
  return postGraphQL<{ sceneSaves: SaveRecord[] }>(
    `
      query SceneSaves($sceneId: UUID!) {
        sceneSaves(sceneId: $sceneId) { ${SAVE_FIELDS} }
      }
    `,
    { sceneId },
  ).then((data) => data.sceneSaves);
}

/** A scene's active effects, and those that ended in the last hour. */
export function getSceneEffects(
  sceneId: string,
): Promise<ActiveEffectRecord[]> {
  return postGraphQL<{ sceneEffects: ActiveEffectRecord[] }>(
    `
      query SceneEffects($sceneId: UUID!) {
        sceneEffects(sceneId: $sceneId) { ${EFFECT_FIELDS} }
      }
    `,
    { sceneId },
  ).then((data) => data.sceneEffects);
}

/** End an active effect: its conditions go. */
export function endActiveEffect(effectId: string): Promise<ActiveEffectRecord> {
  return postGraphQL<{ endActiveEffect: ActiveEffectRecord }>(
    `
      mutation EndActiveEffect($effectId: UUID!) {
        endActiveEffect(effectId: $effectId) { ${EFFECT_FIELDS} }
      }
    `,
    { effectId },
  ).then((data) => data.endActiveEffect);
}

/** Any member: whether players roll their own saves (R7). */
export function getWorldPlayersRollSaves(worldId: string): Promise<boolean> {
  return postGraphQL<{ world: { playersRollSaves: boolean } | null }>(
    `
      query WorldPlayersRollSaves($id: UUID!) {
        world(id: $id) { playersRollSaves }
      }
    `,
    { id: worldId },
  ).then((data) => data.world?.playersRollSaves ?? false);
}

/** Game Master only: whether players roll their own saves. */
export function updateWorldPlayersRollSaves(
  worldId: string,
  enabled: boolean,
): Promise<boolean> {
  return postGraphQL<{
    updateWorldPlayersRollSaves: { playersRollSaves: boolean };
  }>(
    `
      mutation UpdateWorldPlayersRollSaves($worldId: UUID!, $enabled: Boolean!) {
        updateWorldPlayersRollSaves(worldId: $worldId, enabled: $enabled) {
          playersRollSaves
        }
      }
    `,
    { worldId, enabled },
  ).then((data) => data.updateWorldPlayersRollSaves.playersRollSaves);
}

/** An ability's rules (a `RulesBlock`); null clears them. Editor only. */
export function setAbilityRules(
  abilityId: string,
  rules: unknown,
): Promise<unknown> {
  return postGraphQL<{ setAbilityRules: { rules: unknown } }>(
    `
      mutation SetAbilityRules($abilityId: UUID!, $rules: JSON!) {
        setAbilityRules(abilityId: $abilityId, rules: $rules) { id rules }
      }
    `,
    { abilityId, rules },
  ).then((data) => data.setAbilityRules.rules);
}

/** An item's rules, as `setAbilityRules`. */
export function setItemRules(itemId: string, rules: unknown): Promise<unknown> {
  return postGraphQL<{ setItemRules: { rules: unknown } }>(
    `
      mutation SetItemRules($itemId: UUID!, $rules: JSON!) {
        setItemRules(itemId: $itemId, rules: $rules) { id rules }
      }
    `,
    { itemId, rules },
  ).then((data) => data.setItemRules.rules);
}

/** An ability's rules as stored, or null. */
export function getAbilityRules(abilityId: string): Promise<unknown> {
  return postGraphQL<{ ability: { rules: unknown } }>(
    `
      query AbilityRules($abilityId: UUID!) {
        ability(abilityId: $abilityId) { rules }
      }
    `,
    { abilityId },
  ).then((data) => data.ability.rules ?? null);
}

/** An item's rules as stored, or null. */
export function getItemRules(itemId: string): Promise<unknown> {
  return postGraphQL<{ item: { rules: unknown } }>(
    `
      query ItemRules($itemId: UUID!) {
        item(itemId: $itemId) { rules }
      }
    `,
    { itemId },
  ).then((data) => data.item.rules ?? null);
}
