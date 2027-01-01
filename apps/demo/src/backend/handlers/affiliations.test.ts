/** Spec 132: home towns and factions over the demo's cast and lore. */
import { beforeEach, describe, expect, it } from "vitest";
import { freshWorld, must, refusal, viewAs } from "../testing/world";
import { demoState } from "../state";

const SET = `mutation ($input: SetActorsAffiliationInput!) {
  setActorsAffiliation(input: $input)
}`;
const GALLERY = `query ($worldId: UUID!) {
  actorsGallery(worldId: $worldId) {
    actors {
      actorId
      homeTown { text loreEntryId loreSlug }
      faction { text loreEntryId loreSlug }
    }
  }
}`;
const OF_ENTRY = `query ($loreEntryId: UUID!) {
  actorsOfLoreEntry(loreEntryId: $loreEntryId) { label isNpc kind }
}`;

const idOf = (castKey: string) =>
  demoState().actors.find((a) => a.castKey === castKey)!.id as string;
const entry = (slug: string) => demoState().lore.find((e) => e.slug === slug)!;

async function cardOf(castKey: string) {
  const { actorsGallery } = await must(GALLERY, {
    worldId: demoState().world.id,
  });
  return actorsGallery.actors.find(
    (a: { actorId: string }) => a.actorId === idOf(castKey),
  );
}

const set = (castKeys: string[], rest: object) =>
  ({ input: { actorIds: castKeys.map(idOf), kind: "HOME", ...rest } }) as const;

beforeEach(async () => {
  await freshWorld("gm");
});

describe("where an actor belongs", () => {
  it("follows the lore entry, and is gone with it", async () => {
    const path = entry("the-grassy-path");
    await must(SET, set(["fighter"], { loreEntryId: path.id }));
    path.title = "The Green Path";
    expect((await cardOf("fighter")).homeTown).toMatchObject({
      text: "The Green Path",
      loreSlug: "the-grassy-path",
    });
    await must(`mutation ($id: UUID!) { deleteLoreEntry(loreEntryId: $id) }`, {
      id: path.id,
    });
    expect((await cardOf("fighter")).homeTown).toBeNull();
  });

  it("sets several at once, and clears with nothing", async () => {
    await must(SET, set(["fighter", "goblin"], { text: " The  Low Road " }));
    expect((await cardOf("goblin")).homeTown.text).toBe("The Low Road");
    expect((await cardOf("goblin")).faction.text).toBe("The Brushwood Band");
    await must(SET, set(["fighter", "goblin"], {}));
    expect((await cardOf("fighter")).homeTown).toBeNull();
  });

  it("refuses an entry of the wrong kind", async () => {
    expect(
      await refusal(
        SET,
        set(["fighter"], { loreEntryId: entry("the-brushwood-band").id }),
      ),
    ).toBe("Choose a place or faction from this world's lore");
  });

  it("lets a player change only the character they play", async () => {
    entry("the-grassy-path").hidden = true;
    viewAs("player");
    await must(SET, set(["fighter"], { text: "Fen" }));
    expect((await cardOf("fighter")).homeTown.text).toBe("Fen");
    expect(
      await refusal(
        SET,
        set(["fighter"], { loreEntryId: entry("the-grassy-path").id }),
      ),
    ).toBe("Choose a place or faction from this world's lore");
    expect(await refusal(SET, set(["goblin"], { text: "Fen" }))).toBe(
      "Actor not found",
    );
  });

  it("names nobody a player may not know of", async () => {
    const id = entry("the-brushwood-band").id;
    const read = async () =>
      (await must(OF_ENTRY, { loreEntryId: id })).actorsOfLoreEntry;
    expect(await read()).toMatchObject([{ isNpc: true, kind: "FACTION" }]);
    viewAs("player");
    expect(await read()).toEqual([]);
  });
});
