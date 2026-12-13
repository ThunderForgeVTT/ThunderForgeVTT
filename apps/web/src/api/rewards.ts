import { postGraphQL } from "@/api/graphqlClient";
import { OBJECTIVE_FIELDS } from "@/api/objectives";
import { REWARD_GRANT_FIELDS } from "@/api/rewardFields";
import type { ObjectiveRecord } from "@/types/objectives";
import type {
  GrantRewardInput,
  PlannedRewardInput,
  RewardGrantRecord,
  RewardUnitRecord,
} from "@/types/rewards";

/** Spec 106: the currencies and advancement the world's system declares. */
export async function getRewardUnits(
  worldId: string,
): Promise<RewardUnitRecord[]> {
  const data = await postGraphQL<{ rewardUnits: RewardUnitRecord[] }>(
    `query RewardUnits($worldId: UUID!) { rewardUnits(worldId: $worldId) { id label short kind } }`,
    { worldId },
  );
  return data.rewardUnits;
}

export async function addPlannedReward(
  objectiveId: string,
  input: PlannedRewardInput,
): Promise<ObjectiveRecord> {
  const data = await postGraphQL<{ addPlannedReward: ObjectiveRecord }>(
    `
      mutation AddPlannedReward($objectiveId: UUID!, $input: PlannedRewardInput!) {
        addPlannedReward(objectiveId: $objectiveId, input: $input) { ${OBJECTIVE_FIELDS} }
      }
    `,
    { objectiveId, input },
  );
  return data.addPlannedReward;
}

export async function updatePlannedReward(
  id: string,
  input: PlannedRewardInput,
): Promise<ObjectiveRecord> {
  const data = await postGraphQL<{ updatePlannedReward: ObjectiveRecord }>(
    `
      mutation UpdatePlannedReward($id: UUID!, $input: PlannedRewardInput!) {
        updatePlannedReward(id: $id, input: $input) { ${OBJECTIVE_FIELDS} }
      }
    `,
    { id, input },
  );
  return data.updatePlannedReward;
}

export async function removePlannedReward(
  id: string,
): Promise<ObjectiveRecord> {
  const data = await postGraphQL<{ removePlannedReward: ObjectiveRecord }>(
    `
      mutation RemovePlannedReward($id: UUID!) {
        removePlannedReward(id: $id) { ${OBJECTIVE_FIELDS} }
      }
    `,
    { id },
  );
  return data.removePlannedReward;
}

export async function grantReward(
  input: GrantRewardInput,
): Promise<RewardGrantRecord> {
  const data = await postGraphQL<{ grantReward: RewardGrantRecord }>(
    `
      mutation GrantReward($input: GrantRewardInput!) {
        grantReward(input: $input) { ${REWARD_GRANT_FIELDS} }
      }
    `,
    { input },
  );
  return data.grantReward;
}

export async function revokeRewardGrant(
  grantId: string,
): Promise<RewardGrantRecord> {
  const data = await postGraphQL<{ revokeRewardGrant: RewardGrantRecord }>(
    `
      mutation RevokeRewardGrant($grantId: UUID!) {
        revokeRewardGrant(grantId: $grantId) { ${REWARD_GRANT_FIELDS} }
      }
    `,
    { grantId },
  );
  return data.revokeRewardGrant;
}
