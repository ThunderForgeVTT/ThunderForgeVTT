import { postGraphQL } from "@/api/graphqlClient";
import { REWARD_GRANT_FIELDS } from "@/api/rewardFields";
import type { RewardGrantRecord } from "@/types/rewards";

/** Spec 106 US6: one arrival in, or departure from, an inventory. */
export type InventoryMovementReason =
  | "REWARD"
  | "ADDED"
  | "PICKED_UP"
  | "REVOKED";

export interface InventoryMovementRecord {
  id: string;
  actorId: string;
  actorLabel: string;
  itemId: string | null;
  itemName: string;
  quantity: number;
  reason: InventoryMovementReason;
  grant: RewardGrantRecord | null;
  byName: string;
  createdAt: string;
}

const MOVEMENT_FIELDS = `
  id actorId actorLabel itemId itemName quantity reason byName createdAt
  grant { ${REWARD_GRANT_FIELDS} }
`;

export async function getInventoryOrigins(
  actorId: string,
): Promise<InventoryMovementRecord[]> {
  const data = await postGraphQL<{
    inventoryOrigins: InventoryMovementRecord[];
  }>(
    `query InventoryOrigins($actorId: UUID!) { inventoryOrigins(actorId: $actorId) { ${MOVEMENT_FIELDS} } }`,
    { actorId },
  );
  return data.inventoryOrigins;
}

export async function getItemReceipts(
  itemId: string,
): Promise<InventoryMovementRecord[]> {
  const data = await postGraphQL<{ itemReceipts: InventoryMovementRecord[] }>(
    `query ItemReceipts($itemId: UUID!) { itemReceipts(itemId: $itemId) { ${MOVEMENT_FIELDS} } }`,
    { itemId },
  );
  return data.itemReceipts;
}

/** "Reward for Clear the chapel, granted by mara", "Picked up". */
export function describeMovement(m: InventoryMovementRecord): string {
  switch (m.reason) {
    case "REWARD":
      return m.grant?.objectiveTitle
        ? `Reward for ${m.grant.objectiveTitle}, granted by ${m.byName}`
        : `A reward, granted by ${m.byName}`;
    case "PICKED_UP":
      return "Picked up";
    case "REVOKED":
      return `Taken back by ${m.byName}`;
    default:
      return `Added by ${m.byName}`;
  }
}
