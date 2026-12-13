/** Spec 106 US4: the fields of a planned reward and of a grant. Kept apart
 * from `rewards.ts` so the objective query can name them without a cycle. */
export const PLANNED_REWARD_FIELDS = `
  id objectiveId taskId kind itemId itemName amount unit unitLabel
  title body known granted position
`;

export const REWARD_GRANT_FIELDS = `
  id objectiveId objectiveTitle taskId plannedRewardId kind itemId itemName
  amount unit unitLabel title body share grantedAt grantedByName revokedAt
  receipts { actorId actorLabel amount takenBack shortfall }
`;
