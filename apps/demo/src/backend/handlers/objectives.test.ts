/** Spec 106 in the demo: objectives are hidden until shown, steps too. */
import { beforeEach, describe, expect, it } from "vitest";
import { ask, freshWorld, must, viewAs } from "../testing/world";
import { demoState } from "../state";

const CREATE = `mutation ($w: UUID!, $input: ObjectiveInput!) {
  createObjective(worldId: $w, input: $input) { id status tasks { id } }
}`;
const ADD = `mutation ($o: UUID!, $input: ObjectiveTaskInput!) {
  addObjectiveTask(objectiveId: $o, input: $input) { id tasks { id title hidden } }
}`;
const SETTLE = `mutation ($t: UUID!, $s: ObjectiveTaskStatus!) {
  settleObjectiveTask(taskId: $t, status: $s) { id tasks { id status } }
}`;
const REVEAL = `mutation ($w: UUID!, $id: UUID!) {
  reveal(worldId: $w, target: OBJECTIVE, targetId: $id) { id }
}`;
const LIST = `query ($w: UUID!) {
  worldObjectives(worldId: $w) { id title tasks { id title hidden } shownTo { id } secret }
}`;

beforeEach(async () => {
  await freshWorld("gm");
});

describe("objectives", () => {
  it("reach a player once shown, without the hidden step until it is cleared", async () => {
    const w = demoState().world.id;
    const created = await must(CREATE, {
      w,
      input: { title: "Clear the chapel", tags: ["Main"] },
    });
    const o = created.createObjective.id;
    await must(ADD, { o, input: { title: "Find the relic" } });
    const added = await must(ADD, {
      o,
      input: { title: "Lift the curse", hidden: true },
    });
    const hidden = added.addObjectiveTask.tasks[1].id;

    viewAs("player");
    expect((await must(LIST, { w })).worldObjectives).toEqual([]);

    viewAs("gm");
    await must(REVEAL, { w, id: o });
    viewAs("player");
    const shown = (await must(LIST, { w })).worldObjectives;
    expect(shown).toHaveLength(1);
    expect(shown[0].tasks.map((t: { title: string }) => t.title)).toEqual([
      "Find the relic",
    ]);
    expect(shown[0].shownTo).toEqual([]);

    const refused = await ask(SETTLE, { t: hidden, s: "CLEARED" });
    expect(refused.errors?.[0]?.message).toMatch(/Game Master/);

    viewAs("gm");
    await must(SETTLE, { t: hidden, s: "CLEARED" });
    viewAs("player");
    const after = (await must(LIST, { w })).worldObjectives;
    expect(after[0].tasks).toHaveLength(2);
    expect(after[0].tasks.every((t: { hidden: boolean }) => !t.hidden)).toBe(
      true,
    );
  });
});
