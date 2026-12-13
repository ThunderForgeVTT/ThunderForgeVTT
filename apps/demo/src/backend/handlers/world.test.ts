/**
 * Session notes are the Game Master's alone (spec 105 FR-018); players read
 * the recap written for them. The demo keeps both in this browser.
 */
import { beforeEach, describe, expect, it } from "vitest";
import { ask, freshWorld, must, refused, viewAs } from "../testing/world";
import { demoState } from "../state";

const SAVE = `mutation ($input: UpdateWorldSessionNotesInput!) {
  updateWorldSessionNotes(input: $input) { id sessionNotes }
}`;
const READ = `query ($id: UUID!) { world(id: $id) { sessionNotes } }`;

beforeEach(async () => {
  await freshWorld("gm");
});

describe("session notes", () => {
  it("are saved by the Game Master and kept from a player", async () => {
    const worldId = demoState().world.id;
    const saved = await must(SAVE, {
      input: { worldId, notes: "Goblins owe the party a cart." },
    });
    expect(saved.updateWorldSessionNotes.sessionNotes).toBe(
      "Goblins owe the party a cart.",
    );

    viewAs("player");
    const read = await must(READ, { id: worldId });
    expect(read.world.sessionNotes).toBeNull();
    expect(refused).toEqual([]);
  });

  it("take an empty string as a real save", async () => {
    const worldId = demoState().world.id;
    await must(SAVE, { input: { worldId, notes: "Something" } });
    const saved = await must(SAVE, { input: { worldId, notes: "" } });
    expect(saved.updateWorldSessionNotes.sessionNotes).toBe("");
  });

  it("are not a player's to write", async () => {
    viewAs("player");
    const answer = await ask(SAVE, {
      input: { worldId: demoState().world.id, notes: "Mine now" },
    });
    expect(answer.errors?.[0]?.message).toBe(
      "Only the DM (Owner or GM) may update session notes",
    );
    expect(demoState().world.sessionNotes).toBeNull();
    expect(refused).toEqual([]);
  });
});

const RECAP = `mutation ($worldId: UUID!, $recap: String!) {
  updateWorldPlayersRecap(worldId: $worldId, recap: $recap) {
    playersRecap playersRecapHtml playersRecapUpdatedAt
  }
}`;
const READ_RECAP = `query ($id: UUID!) {
  world(id: $id) { playersRecap playersRecapHtml }
}`;

describe("the players' recap", () => {
  it("is written by the Game Master, read by a player, and cleared empty", async () => {
    const worldId = demoState().world.id;
    const saved = await must(RECAP, {
      worldId,
      recap: "You reached **Ravenhold**.",
    });
    expect(saved.updateWorldPlayersRecap.playersRecapHtml).toContain(
      "<strong>Ravenhold</strong>",
    );
    expect(saved.updateWorldPlayersRecap.playersRecapUpdatedAt).toBeTruthy();

    viewAs("player");
    const read = await must(READ_RECAP, { id: worldId });
    expect(read.world.playersRecap).toBe("You reached **Ravenhold**.");
    const refusal = await ask(RECAP, { worldId, recap: "Mine" });
    expect(refusal.errors?.[0]?.message).toBe(
      "Only the Game Master writes the players' recap",
    );

    viewAs("gm");
    const cleared = await must(RECAP, { worldId, recap: "  " });
    expect(cleared.updateWorldPlayersRecap.playersRecap).toBeNull();
    expect(refused).toEqual([]);
  });

  it("lists the player's claimed character as theirs", async () => {
    viewAs("player");
    const mine = await must(
      `query ($id: UUID!) { myCharacters(worldId: $id) { id } }`,
      {
        id: demoState().world.id,
      },
    );
    const claimed = demoState().claimedActorId;
    expect(mine.myCharacters.map((a: { id: string }) => a.id)).toEqual(
      claimed ? [claimed] : [],
    );
  });
});
