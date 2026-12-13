/** Spec 106 US4-US6 in the demo: written rewards, granted once, and an empty log. */
import { beforeEach, describe, expect, it } from "vitest";
import { ask, freshWorld, must, viewAs } from "../testing/world";
import { demoState } from "../state";

const CREATE = `mutation ($w: UUID!, $input: ObjectiveInput!) {
  createObjective(worldId: $w, input: $input) { id }
}`;
const PLAN = `mutation ($o: UUID!, $input: PlannedRewardInput!) {
  addPlannedReward(objectiveId: $o, input: $input) { id rewards { id } }
}`;
const REVEAL = `mutation ($w: UUID!, $id: UUID!) {
  reveal(worldId: $w, target: OBJECTIVE, targetId: $id) { id }
}`;
const GRANT = `mutation ($input: GrantRewardInput!) {
  grantReward(input: $input) { id receipts { actorId } }
}`;
const REVOKE = `mutation ($g: UUID!) { revokeRewardGrant(grantId: $g) { id revokedAt } }`;
const REWARDS = `query ($w: UUID!) { worldObjectives(worldId: $w) { rewards { id title } } }`;
const LOG = `query ($w: UUID!) { objectiveLog(worldId: $w) { entries { action } } }`;

beforeEach(async () => {
  await freshWorld("gm");
});

describe("rewards", () => {
  it("are written only, granted once, and regrantable once taken back", async () => {
    const state = demoState();
    const w = state.world.id;
    const o = (await must(CREATE, { w, input: { title: "Clear the chapel" } }))
      .createObjective.id;
    const refused = await ask(PLAN, {
      o,
      input: { kind: "CURRENCY", amount: 50, unit: "gp" },
    });
    expect(refused.errors?.[0]?.message).toMatch(/boon or written reward/);
    const plan = await must(PLAN, {
      o,
      input: { kind: "BOON", title: "The abbot's blessing", known: true },
    });
    const reward = plan.addPlannedReward.rewards[0].id;
    await must(REVEAL, { w, id: o });

    viewAs("player");
    expect((await must(REWARDS, { w })).worldObjectives[0].rewards).toEqual([
      { id: reward, title: "The abbot's blessing" },
    ]);
    expect((await ask(GRANT, { input: { worldId: w } })).errors).toBeDefined();

    viewAs("gm");
    const actorId = state.actors[0].id;
    const grant = await must(GRANT, {
      input: { worldId: w, plannedRewardId: reward, actorIds: [actorId] },
    });
    expect(grant.grantReward.receipts).toEqual([{ actorId }]);
    const again = await ask(GRANT, {
      input: { worldId: w, plannedRewardId: reward, actorIds: [actorId] },
    });
    expect(again.errors?.[0]?.message).toMatch(/already granted/);

    viewAs("player");
    expect((await must(REWARDS, { w })).worldObjectives[0].rewards).toEqual([]);

    viewAs("gm");
    await must(REVOKE, { g: grant.grantReward.id });
    await must(GRANT, {
      input: { worldId: w, plannedRewardId: reward, actorIds: [actorId] },
    });
    expect((await must(LOG, { w })).objectiveLog.entries).toEqual([]);
  });
});
