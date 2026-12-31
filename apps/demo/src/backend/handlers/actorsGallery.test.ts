/** Spec 132: the Actors page over the demo's cast, and conversion both ways. */
import { beforeEach, describe, expect, it } from "vitest";
import { freshWorld, must, refusal, viewAs } from "../testing/world";
import { DEMO_PLAYER } from "../../seed/world";
import { demoState } from "../state";

const GALLERY = `query ($worldId: UUID!) {
  actorsGallery(worldId: $worldId) {
    fields { key label }
    actors {
      actorId label isNpc visibleToPlayers offered player { username }
      mayEdit level classes race creatureType changedAt
    }
  }
}`;
const CONVERT = `mutation ($actorId: UUID!, $isNpc: Boolean!) {
  convertActor(actorId: $actorId, isNpc: $isNpc) { id isNpc visibleToPlayers availableForClaim }
}`;

const idOf = (castKey: string) =>
  demoState().actors.find((a) => a.castKey === castKey)!.id as string;

async function gallery() {
  const { actorsGallery } = await must(GALLERY, {
    worldId: demoState().world.id,
  });
  return actorsGallery;
}

async function cardOf(castKey: string) {
  const actorId = idOf(castKey);
  return (await gallery()).actors.find(
    (a: { actorId: string }) => a.actorId === actorId,
  );
}

beforeEach(async () => {
  await freshWorld("gm");
});

describe("the gallery", () => {
  it("speaks the game system's words and reads its sheets", async () => {
    expect((await gallery()).fields).toEqual([
      { key: "LEVEL", label: "Level" },
      { key: "CLASS", label: "Class" },
      { key: "RACE", label: "Race" },
      { key: "TYPE", label: "Creature type" },
    ]);
    expect(await cardOf("fighter")).toMatchObject({
      isNpc: false,
      level: 3,
      classes: ["Fighter"],
      race: "Human",
      player: { username: DEMO_PLAYER.username },
      offered: false,
    });
    const goblin = await cardOf("goblin");
    expect(goblin).toMatchObject({ isNpc: true, level: null, classes: [] });
    expect(goblin.creatureType).toBeTruthy();
  });

  it("never sends a player a hidden NPC, nor who can see what", async () => {
    viewAs("player");
    const { actors } = await gallery();
    const hidden = idOf("goblin");
    expect(actors.some((a: { actorId: string }) => a.actorId === hidden)).toBe(
      false,
    );
    expect(
      actors.every(
        (a: { visibleToPlayers: unknown }) => a.visibleToPlayers === null,
      ),
    ).toBe(true);
  });
});

describe("conversion", () => {
  it("hides a character that becomes an NPC, and offers one that comes back", async () => {
    demoState().claimedActorId = null;
    const actorId = idOf("fighter");
    expect(
      (await must(CONVERT, { actorId, isNpc: true })).convertActor,
    ).toMatchObject({
      isNpc: true,
      visibleToPlayers: false,
      availableForClaim: false,
    });
    expect(
      (await must(CONVERT, { actorId, isNpc: false })).convertActor,
    ).toMatchObject({ isNpc: false, availableForClaim: true });
    // The sheet came through both ways.
    expect(await cardOf("fighter")).toMatchObject({
      level: 3,
      classes: ["Fighter"],
    });
  });

  it("refuses a character a player holds, and says what to do first", async () => {
    const actorId = idOf("fighter");
    demoState().claimedActorId = actorId;
    expect(await refusal(CONVERT, { actorId, isNpc: true })).toContain(
      "Free it from its player first",
    );
    expect((await cardOf("fighter")).isNpc).toBe(false);
  });

  it("is the Game Master's alone", async () => {
    viewAs("player");
    expect(
      await refusal(CONVERT, { actorId: idOf("fighter"), isNpc: true }),
    ).toContain("Only the Game Master");
  });
});
