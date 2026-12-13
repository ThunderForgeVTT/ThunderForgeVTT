/** Spec 105 US4 in the demo: showing, secrets, withdrawing. */
import { beforeEach, describe, expect, it } from "vitest";
import { ask, freshWorld, must, viewAs } from "../testing/world";
import { demoState } from "../state";

const REVEAL = `mutation ($w: UUID!, $t: RevealTarget!, $id: UUID!, $to: [UUID!]) {
  reveal(worldId: $w, target: $t, targetId: $id, toActorIds: $to) { id toActorId }
}`;
const KNOW = `query ($w: UUID!, $a: UUID!) {
  actorKnowledge(worldId: $w, actorId: $a) { met { id } knows { id } secretIds }
}`;
const LORE = `query ($w: UUID!) { worldLoreEntries(worldId: $w) { id } }`;

beforeEach(async () => {
  await freshWorld("gm");
});

describe("reveals", () => {
  it("show a hidden NPC to the party and a hidden entry to one character", async () => {
    const state = demoState();
    const w = state.world.id;
    const hero = state.claimedActorId!;
    expect(hero).toBeTruthy();
    const npc = state.actors.find((a) => a.isNpc)!;
    npc.visibleToPlayers = false;
    const entry = state.lore[0];
    entry.hidden = true;

    await must(REVEAL, { w, t: "ACTOR", id: npc.id });
    await must(REVEAL, { w, t: "LORE_ENTRY", id: entry.id, to: [hero] });
    // Twice is once.
    const again = await must(REVEAL, { w, t: "ACTOR", id: npc.id });
    expect(again.reveal).toHaveLength(1);

    viewAs("player");
    const known = await must(KNOW, { w, a: hero });
    expect(known.actorKnowledge.met.map((a: { id: string }) => a.id)).toEqual([
      npc.id,
    ]);
    expect(known.actorKnowledge.secretIds).toEqual([entry.id]);
    const lore = await must(LORE, { w });
    expect(lore.worldLoreEntries.map((e: { id: string }) => e.id)).toContain(
      entry.id,
    );
    const refused = await ask(REVEAL, { w, t: "ACTOR", id: npc.id });
    expect(refused.errors?.[0]?.message).toMatch(/Only the Game Master/);

    viewAs("gm");
    const shown = demoState().reveals!.find((r) => r.targetId === entry.id)!;
    await must(`mutation ($id: UUID!) { withdrawReveal(revealId: $id) }`, {
      id: shown.id,
    });
    viewAs("player");
    const after = await must(LORE, { w });
    expect(
      after.worldLoreEntries.map((e: { id: string }) => e.id),
    ).not.toContain(entry.id);
  });
});
