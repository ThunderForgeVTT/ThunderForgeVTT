/**
 * Spec 107 T084: the demo answers the assistant reads with nothing connected,
 * the world's capabilities at their defaults, and no AI-assisted mark.
 */
import { beforeEach, describe, expect, it } from "vitest";
import { freshWorld, must, viewAs } from "../testing/world";
import { demoState } from "../state";

beforeEach(async () => {
  await freshWorld("gm");
});

describe("assistants in the demo", () => {
  it("lists no connected assistants", async () => {
    const got = await must(`{ myAssistantConnections { id } }`);
    expect(got.myAssistantConnections).toEqual([]);
  });

  it("reads the world's capabilities at their defaults, for a GM and a player", async () => {
    const id = demoState().world.id;
    const READ = `query ($id: UUID!) {
      world(id: $id) {
        assistantCapabilities {
          playersConnect playersWrite gameMastersConnect gmCharacterWrite updatedAt
        }
      }
    }`;
    const expected = {
      playersConnect: false,
      playersWrite: false,
      gameMastersConnect: true,
      gmCharacterWrite: false,
      updatedAt: null,
    };
    expect((await must(READ, { id })).world.assistantCapabilities).toEqual(
      expected,
    );
    viewAs("player");
    expect((await must(READ, { id })).world.assistantCapabilities).toEqual(
      expected,
    );
  });

  it("marks no lore as AI-assisted", async () => {
    const got = await must(
      `query ($id: UUID!) { worldLoreEntries(worldId: $id) { aiAssisted { client } } }`,
      { id: demoState().world.id },
    );
    for (const entry of got.worldLoreEntries) {
      expect(entry.aiAssisted).toBeNull();
    }
  });
});
