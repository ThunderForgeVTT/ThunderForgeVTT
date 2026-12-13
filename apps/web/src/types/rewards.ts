/** Spec 106 US4: what an objective may give, and what it gave. */
export type RewardKind = "ITEM" | "CURRENCY" | "ADVANCEMENT" | "BOON" | "TEXT";
export type RewardShare = "EACH" | "SHARED";

/** A currency or advancement the world's game system declares. */
export interface RewardUnitRecord {
  id: string;
  label: string;
  short: string | null;
  kind: RewardKind;
}

export interface PlannedRewardRecord {
  id: string;
  objectiveId: string;
  taskId: string | null;
  kind: RewardKind;
  itemId: string | null;
  itemName: string | null;
  amount: number | null;
  unit: string | null;
  unitLabel: string | null;
  title: string | null;
  body: string | null;
  known: boolean;
  /** A grant of it stands. */
  granted: boolean;
  position: number;
}

export interface PlannedRewardInput {
  taskId?: string | null;
  kind: RewardKind;
  itemId?: string | null;
  amount?: number | null;
  unit?: string | null;
  title?: string | null;
  body?: string | null;
  known?: boolean;
}

export interface RewardReceiptRecord {
  actorId: string;
  actorLabel: string;
  amount: number;
  takenBack: number;
  shortfall: number;
}

export interface RewardGrantRecord {
  id: string;
  objectiveId: string | null;
  objectiveTitle: string | null;
  taskId: string | null;
  plannedRewardId: string | null;
  kind: RewardKind;
  itemId: string | null;
  itemName: string | null;
  amount: number | null;
  unit: string | null;
  unitLabel: string | null;
  title: string | null;
  body: string | null;
  share: RewardShare;
  grantedAt: string;
  grantedByName: string;
  revokedAt: string | null;
  receipts: RewardReceiptRecord[];
}

export interface GrantRewardInput {
  worldId: string;
  plannedRewardId?: string | null;
  objectiveId?: string | null;
  taskId?: string | null;
  kind?: RewardKind | null;
  itemId?: string | null;
  amount?: number | null;
  unit?: string | null;
  title?: string | null;
  body?: string | null;
  actorIds: string[];
  share?: RewardShare | null;
}

/** What a reward is, in one line: "30 Gold pieces", "2 × Rope", a boon's name. */
export function describeReward(r: {
  kind: RewardKind;
  itemName: string | null;
  amount: number | null;
  unit: string | null;
  unitLabel: string | null;
  title: string | null;
  body: string | null;
}): string {
  switch (r.kind) {
    case "ITEM":
      return (r.amount ?? 1) > 1
        ? `${r.amount} × ${r.itemName ?? "item"}`
        : (r.itemName ?? "item");
    case "CURRENCY":
    case "ADVANCEMENT":
      return `${r.amount ?? 0} ${r.unitLabel ?? r.unit ?? ""}`.trim();
    case "BOON":
      return r.title ?? "Boon";
    default:
      return r.body ?? "";
  }
}

/** Spec 106 FR-020, as the server splits it: shared amounts divide with
 * the remainder one each to the first listed. */
export function splitReward(
  amount: number,
  count: number,
  share: RewardShare,
): number[] {
  if (count <= 0) return [];
  if (share === "EACH") return Array.from({ length: count }, () => amount);
  const base = Math.floor(amount / count);
  const rest = amount % count;
  return Array.from({ length: count }, (_, i) => base + (i < rest ? 1 : 0));
}
