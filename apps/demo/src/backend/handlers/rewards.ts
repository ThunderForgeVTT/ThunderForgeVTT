/**
 * Spec 106 US4 in the demo: planned rewards and their grants, kept on the
 * objective in this browser, by the server's rules (`graphql/rewards.rs`):
 * only the Game Master plans, grants and takes back; a player sees a
 * planned reward only when marked known and not yet granted, and a grant
 * only through their own character's receipt.
 *
 * The demo world's system declares no currencies and the demo keeps no
 * inventories, so a grant here is a boon or written reward: recorded
 * against each character and applied to nothing, as on the server.
 */
import { GraphQLError } from "graphql";
import { viewerIsGm, viewerUser } from "../actors";
import { EVENT, record } from "../events";
import { demoState, markChanged, type DemoState, type Row } from "../state";

type Args = Record<string, any>; // eslint-disable-line @typescript-eslint/no-explicit-any
type Handler = (args: Args) => unknown;

const ONLY_GM = "Only the Game Master writes and settles objectives";
const WRITTEN_ONLY =
  "The demo's game system declares no currencies and the demo keeps no inventories: grant a boon or written reward";

/** Set by `objectives.ts`, which owns how an objective is read. */
let view: (state: DemoState, objective: Row) => Row = (_, o) => o;
export function setObjectiveView(
  fn: (state: DemoState, objective: Row) => Row,
): void {
  view = fn;
}

function nudge(): void {
  record(EVENT.objectives, { action: "changed" });
  markChanged();
}

function gm(state: DemoState): void {
  if (!viewerIsGm(state)) throw new GraphQLError(ONLY_GM);
}

function objectiveOf(state: DemoState, id: string): Row {
  const o = (state.objectives ?? []).find((x) => x.id === id);
  if (!o) throw new GraphQLError("Objective not found");
  return o;
}

function planned(o: Row): Row[] {
  return (o.plannedRewards ??= []) as Row[];
}

function grantsOf(o: Row): Row[] {
  return (o.rewardGrants ??= []) as Row[];
}

function rewardOwner(state: DemoState, id: string): [Row, Row] {
  for (const o of state.objectives ?? []) {
    const r = planned(o).find((x) => x.id === id);
    if (r) return [o, r];
  }
  throw new GraphQLError("Reward not found");
}

function written(input: Args): Row {
  const kind = String(input.kind);
  if (kind !== "BOON" && kind !== "TEXT") throw new GraphQLError(WRITTEN_ONLY);
  const title = String(input.title ?? "").trim() || null;
  const body = String(input.body ?? "").trim() || null;
  if (kind === "BOON" && !title) throw new GraphQLError("A boon needs a name");
  if (kind === "TEXT" && !body) throw new GraphQLError("Write what is given");
  return {
    kind,
    taskId: input.taskId ?? null,
    itemId: null,
    itemName: null,
    amount: null,
    unit: null,
    unitLabel: null,
    title,
    body,
  };
}

function standing(o: Row, rewardId: string): boolean {
  return grantsOf(o).some(
    (g) => g.plannedRewardId === rewardId && !g.revokedAt,
  );
}

/** The `rewards` and `grants` of an objective, for this viewer. */
export function rewardsView(
  state: DemoState,
  o: Row,
  taskIds: string[],
): { rewards: Row[]; grants: Row[] } {
  const isGm = viewerIsGm(state);
  const mine = state.claimedActorId;
  const rewards = planned(o)
    .map((r): Row => ({ ...r, granted: standing(o, r.id as string) }))
    .filter(
      (r) =>
        isGm ||
        (r.known &&
          !r.granted &&
          (!r.taskId || taskIds.includes(r.taskId as string))),
    );
  const grants = grantsOf(o)
    .map((g) => ({
      ...g,
      receipts: (g.receipts as Row[]).filter((r) => isGm || r.actorId === mine),
    }))
    .filter((g) => isGm || g.receipts.length > 0);
  return { rewards, grants };
}

export const rewardQueries: Record<string, Handler> = {
  rewardUnits: () => [],
  // Spec 106 US5: the demo keeps no history of its objectives, so the log
  // is empty rather than made up.
  objectiveLog: () => ({ entries: [], nextBefore: null }),
  // Spec 106 US6: the demo keeps no inventories, so nothing has moved.
  inventoryOrigins: () => [],
  itemReceipts: () => [],
};

export const rewardMutations: Record<string, Handler> = {
  addPlannedReward: ({ objectiveId, input }) => {
    const state = demoState();
    gm(state);
    const o = objectiveOf(state, objectiveId);
    planned(o).push({
      id: crypto.randomUUID(),
      objectiveId,
      ...written(input),
      known: Boolean(input.known),
      position: planned(o).length,
    });
    nudge();
    return view(state, o);
  },
  updatePlannedReward: ({ id, input }) => {
    const state = demoState();
    gm(state);
    const [o, r] = rewardOwner(state, id);
    Object.assign(r, written(input), { known: Boolean(input.known) });
    nudge();
    return view(state, o);
  },
  removePlannedReward: ({ id }) => {
    const state = demoState();
    gm(state);
    const [o] = rewardOwner(state, id);
    o.plannedRewards = planned(o).filter((r) => r.id !== id);
    nudge();
    return view(state, o);
  },
  grantReward: ({ input }) => {
    const state = demoState();
    gm(state);
    let o: Row;
    let what: Row;
    if (input.plannedRewardId) {
      const [owner, r] = rewardOwner(state, input.plannedRewardId);
      if (standing(owner, r.id as string)) {
        throw new GraphQLError("This reward was already granted");
      }
      o = owner;
      what = { ...r, plannedRewardId: r.id };
    } else {
      o = objectiveOf(state, input.objectiveId);
      what = { ...written(input), plannedRewardId: null };
    }
    const ids = (input.actorIds ?? []) as string[];
    if (ids.length === 0) throw new GraphQLError("Choose who receives it");
    const receipts = ids.map((actorId) => {
      const actor = state.actors.find((a) => a.id === actorId);
      if (!actor) {
        throw new GraphQLError("Grant rewards to characters of this world");
      }
      return {
        actorId,
        actorLabel: actor.label,
        amount: 0,
        takenBack: 0,
        shortfall: 0,
      };
    });
    const grant: Row = {
      id: crypto.randomUUID(),
      objectiveId: o.id,
      objectiveTitle: o.title,
      taskId: what.taskId ?? null,
      plannedRewardId: what.plannedRewardId,
      kind: what.kind,
      itemId: null,
      itemName: null,
      amount: null,
      unit: null,
      unitLabel: null,
      title: what.title ?? null,
      body: what.body ?? null,
      share: "EACH",
      grantedAt: new Date().toISOString(),
      grantedByName: viewerUser(state).username,
      revokedAt: null,
      receipts,
    };
    grantsOf(o).unshift(grant);
    nudge();
    return grant;
  },
  revokeRewardGrant: ({ grantId }) => {
    const state = demoState();
    gm(state);
    for (const o of state.objectives ?? []) {
      const g = grantsOf(o).find((x) => x.id === grantId);
      if (!g) continue;
      if (g.revokedAt) {
        throw new GraphQLError("This grant was already taken back");
      }
      g.revokedAt = new Date().toISOString();
      nudge();
      return g;
    }
    throw new GraphQLError("Grant not found");
  },
};
