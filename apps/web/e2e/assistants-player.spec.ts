/**
 * Spec 107 US4: a player's assistant sees and does exactly what that player
 * can, as the Game Master allows; and a Game Master's assistant, connected as
 * their own character, reads as that character's player.
 *
 * Every call goes through the MCP endpoint as a stock client sends it, after
 * the consent page; the Game Master's side is the world's own GraphQL.
 */
import type { Page } from "@playwright/test";

import {
  connectThroughConsent,
  switchAssistantsOn,
} from "./fixtures/assistants";
import {
  graphql,
  inviteAndJoinAsPlayer,
  registerAndCreateWorld,
  seatPlayer,
  setWorldSystem,
  uniqueSuffix,
} from "./fixtures/helpers";
import type { McpClient } from "./fixtures/mcpClient";
import { expect, test } from "./fixtures/test";

/** The grant cache holds for 5 seconds; a change shows within 6. */
const WITHIN = { timeout: 6_000, intervals: [250] };

async function must<T>(
  page: Page,
  query: string,
  variables: Record<string, unknown>,
): Promise<T> {
  const result = await graphql<{ data?: T; errors?: { message: string }[] }>(
    page,
    query,
    variables,
  );
  if (result.errors) throw new Error(JSON.stringify(result.errors));
  return result.data as T;
}

async function setCapabilities(
  page: Page,
  worldId: string,
  input: {
    playersConnect: boolean;
    playersWrite: boolean;
    gameMastersConnect: boolean;
    gmCharacterWrite: boolean;
  },
): Promise<void> {
  await must(
    page,
    `
      mutation ($worldId: UUID!, $input: WorldAssistantCapabilitiesInput!) {
        setWorldAssistantCapabilities(worldId: $worldId, input: $input) {
          playersConnect
        }
      }
    `,
    { worldId, input },
  );
}

async function createActor(
  page: Page,
  worldId: string,
  gameSystemId: string,
  label: string,
  isNpc: boolean,
): Promise<string> {
  const { createActor } = await must<{ createActor: { id: string } }>(
    page,
    `mutation ($input: CreateActorInput!) { createActor(input: $input) { id } }`,
    { input: { worldId, label, isNpc, gameSystemId } },
  );
  return createActor.id;
}

/** What the tool answers, as text: titles and ids alike. */
async function read(
  client: McpClient,
  tool: string,
  worldId: string,
): Promise<string> {
  return JSON.stringify(await client.callJson(tool, { worldId }));
}

/** A write's refusal text, or "" when it went through. */
async function write(
  client: McpClient,
  actorId: string,
  description: string,
): Promise<string> {
  const result = await client.callTool("updateActor", {
    input: { actorId, description },
  });
  return result.isError ? (result.content[0]?.text ?? "refused") : "";
}

async function taggedFor(
  page: Page,
  worldId: string,
  actorId: string,
): Promise<{ username: string; displayName: string } | null> {
  const { worldActors } = await must<{
    worldActors: {
      id: string;
      aiAssisted: {
        client: string;
        assistedFor: { username: string; displayName: string } | null;
      } | null;
    }[];
  }>(
    page,
    `
      query ($worldId: UUID!) {
        worldActors(worldId: $worldId) {
          id
          aiAssisted {
            client
            assistedFor {
              username
              displayName
            }
          }
        }
      }
    `,
    { worldId },
  );
  const tag = worldActors.find((a) => a.id === actorId)?.aiAssisted;
  return tag ? (tag.assistedFor ?? { username: "", displayName: "" }) : null;
}

for (const system of ["dnd5e", "roll_for_shoes"] as const) {
  test(`in a ${system} world, assistants read and write as their characters' players`, async ({
    page,
    browser,
  }) => {
    test.setTimeout(240_000);
    await switchAssistantsOn(browser);
    const suffix = uniqueSuffix();
    const worldName = `Assistant Player ${system} ${suffix}`;
    const worldId = await registerAndCreateWorld(
      page,
      worldName,
      "e2eassistplay",
    );
    await setWorldSystem(page, worldId, system);

    const player = await inviteAndJoinAsPlayer(browser, page, worldId);
    try {
      await seatPlayer(page, player, worldId, "Wren");
      const { myActorClaim, me } = await must<{
        myActorClaim: { actorId: string };
        me: { username: string };
      }>(
        player,
        `
          query ($worldId: UUID!) {
            myActorClaim(worldId: $worldId) {
              actorId
            }
            me {
              username
            }
          }
        `,
        { worldId },
      );
      const wren = myActorClaim.actorId;

      const npc = await createActor(
        page,
        worldId,
        system,
        `Grukk ${suffix}`,
        true,
      );
      const thorne = await createActor(
        page,
        worldId,
        system,
        `Thorne ${suffix}`,
        false,
      );
      // Thorne is the Game Master's own character: a player character they
      // made and play themselves (a Game Master never claims one).
      const secret = `The abbot's secret ${suffix}`;
      const { createLoreEntry } = await must<{
        createLoreEntry: { id: string };
      }>(
        page,
        `mutation ($input: CreateLoreEntryInput!) { createLoreEntry(input: $input) { id } }`,
        { input: { worldId, title: secret, content: "Hidden.", hidden: true } },
      );
      const lore = createLoreEntry.id;

      await setCapabilities(page, worldId, {
        playersConnect: true,
        playersWrite: true,
        gameMastersConnect: true,
        gmCharacterWrite: false,
      });

      const { client: wrens } = await connectThroughConsent(
        player,
        worldName,
        "As Wren",
        "world:read characters:write",
      );

      await test.step("the player's assistant reads only what was shown, and follows a reveal and its withdrawal", async () => {
        expect(await read(wrens, "worldLoreEntries", worldId)).not.toContain(
          secret,
        );
        const actors = await read(wrens, "worldActors", worldId);
        expect(actors).toContain(wren);
        expect(actors).not.toContain(npc);

        const { reveal } = await must<{ reveal: { id: string }[] }>(
          page,
          `mutation ($w: UUID!, $id: UUID!) { reveal(worldId: $w, target: LORE_ENTRY, targetId: $id) { id } }`,
          { w: worldId, id: lore },
        );
        await expect
          .poll(() => read(wrens, "worldLoreEntries", worldId), WITHIN)
          .toContain(secret);
        await must(
          page,
          `mutation ($id: UUID!) { withdrawReveal(revealId: $id) }`,
          { id: reveal[0]!.id },
        );
        await expect
          .poll(() => read(wrens, "worldLoreEntries", worldId), WITHIN)
          .not.toContain(secret);
      });

      await test.step("it writes its own character, tagged for the player, and nobody else's", async () => {
        expect(await write(wrens, wren, `Wren's backstory ${suffix}`)).toBe("");
        const tag = await taggedFor(page, worldId, wren);
        expect(tag?.username).toBe(me.username);
        await page.goto(`/world/${worldId}/actor/${wren}/view`);
        await page.getByTestId("ai-assisted-tag").click();
        await expect(page.getByTestId("ai-assisted-tag-details")).toContainText(
          `for ${tag!.displayName}`,
        );

        expect(await write(wrens, thorne, "Not mine.")).not.toBe("");
        expect(await write(wrens, npc, "Not mine either.")).not.toBe("");
        expect(await taggedFor(page, worldId, thorne)).toBeNull();
        expect(await taggedFor(page, worldId, npc)).toBeNull();
      });

      await test.step("with players' writing off, a write is refused in the Game Master's words and reads go on", async () => {
        await setCapabilities(page, worldId, {
          playersConnect: true,
          playersWrite: false,
          gameMastersConnect: true,
          gmCharacterWrite: false,
        });
        await expect
          .poll(() => write(wrens, wren, "Again."), WITHIN)
          .toContain("has not allowed assistants to write here");
        expect(await read(wrens, "worldActors", worldId)).toContain(wren);
      });

      await test.step("a Game Master's assistant as their character reads the player view, and writes only that character once allowed", async () => {
        const { client: thornes } = await connectThroughConsent(
          page,
          worldName,
          `As Thorne ${suffix}`,
          "world:read characters:write",
        );
        expect(await read(thornes, "worldLoreEntries", worldId)).not.toContain(
          secret,
        );
        const actors = await read(thornes, "worldActors", worldId);
        expect(actors).toContain(thorne);
        expect(actors).not.toContain(npc);

        expect(await write(thornes, thorne, "Too soon.")).toContain(
          "has not allowed assistants to write here",
        );

        await setCapabilities(page, worldId, {
          playersConnect: true,
          playersWrite: false,
          gameMastersConnect: true,
          gmCharacterWrite: true,
        });
        await expect
          .poll(
            () => write(thornes, thorne, `Thorne's backstory ${suffix}`),
            WITHIN,
          )
          .toBe("");
        expect(await taggedFor(page, worldId, thorne)).not.toBeNull();
        expect(await write(thornes, npc, "An NPC.")).toContain(
          "only its own character",
        );
        expect(await taggedFor(page, worldId, npc)).toBeNull();
      });
    } finally {
      await player.context().close();
    }
  });
}
