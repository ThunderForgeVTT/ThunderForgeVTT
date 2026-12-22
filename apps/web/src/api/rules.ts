// Spec 126 US4: how much of each rules entry runs, a world's coverage, and
// Game Master marks (crates/thunderforge-server/src/graphql/rules.rs).
//
// Statuses are the server's, derived from the data each time: nothing here
// computes one.

import { postGraphQL } from "@/api/graphqlClient";

export type RulesStatusKind = "RUNS" | "PARTLY" | "RULING";

export type RulesEntryKind =
  | "ability"
  | "item"
  | "compendium_entry"
  | "condition";

export interface RulesUnexpressed {
  text: string;
  missingKind: string | null;
}

export interface RulesStatus {
  status: RulesStatusKind;
  unexpressed: RulesUnexpressed[];
  markedByGm: boolean;
  sourcePage: number | null;
}

export interface RulesCoverageKind {
  kind: string;
  runs: number;
  partly: number;
  ruling: number;
  markedByGm: number;
  total: number;
}

export interface RulesCoverage {
  kinds: RulesCoverageKind[];
  missing: { missingKind: string; entries: number }[];
}

export const RULES_STATUS_FIELDS = `
  rulesStatus {
    status
    unexpressed { text missingKind }
    markedByGm
    sourcePage
  }
`;

export async function getWorldRulesCoverage(
  worldId: string,
): Promise<RulesCoverage> {
  const data = await postGraphQL<{ worldRulesCoverage: RulesCoverage }>(
    `query WorldRulesCoverage($worldId: UUID!) {
      worldRulesCoverage(worldId: $worldId) {
        kinds { kind runs partly ruling markedByGm total }
        missing { missingKind entries }
      }
    }`,
    { worldId },
  );
  return data.worldRulesCoverage;
}

export async function getAbilityRulesStatus(
  abilityId: string,
): Promise<RulesStatus | null> {
  const data = await postGraphQL<{
    ability: { rulesStatus: RulesStatus } | null;
  }>(
    `query AbilityRulesStatus($abilityId: UUID!) {
      ability(abilityId: $abilityId) { ${RULES_STATUS_FIELDS} }
    }`,
    { abilityId },
  );
  return data.ability?.rulesStatus ?? null;
}

export async function getItemRulesStatus(
  itemId: string,
): Promise<RulesStatus | null> {
  const data = await postGraphQL<{
    item: { rulesStatus: RulesStatus } | null;
  }>(
    `query ItemRulesStatus($itemId: UUID!) {
      item(itemId: $itemId) { ${RULES_STATUS_FIELDS} }
    }`,
    { itemId },
  );
  return data.item?.rulesStatus ?? null;
}

export async function setRulesMark(
  worldId: string,
  entryKind: RulesEntryKind,
  entryId: string,
  note: string | null,
): Promise<void> {
  await postGraphQL(
    `mutation SetRulesMark($worldId: UUID!, $entryKind: String!, $entryId: String!, $note: String) {
      setRulesMark(worldId: $worldId, entryKind: $entryKind, entryId: $entryId, note: $note)
    }`,
    { worldId, entryKind, entryId, note },
  );
}

export async function clearRulesMark(
  worldId: string,
  entryKind: RulesEntryKind,
  entryId: string,
): Promise<void> {
  await postGraphQL(
    `mutation ClearRulesMark($worldId: UUID!, $entryKind: String!, $entryId: String!) {
      clearRulesMark(worldId: $worldId, entryKind: $entryKind, entryId: $entryId)
    }`,
    { worldId, entryKind, entryId },
  );
}
