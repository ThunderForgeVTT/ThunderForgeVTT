/**
 * Spec 107 US3: a stock MCP client connects through OAuth and the consent
 * page, and every way of taking that away takes it away within 5 seconds.
 */
import type { Page } from "@playwright/test";

import {
  beginAuthorise,
  connectThroughConsent,
  registerOAuthClient,
  switchAssistantsOn,
} from "./fixtures/assistants";
import {
  graphql,
  inviteAndJoinAsPlayer,
  registerAndCreateWorld,
  seatPlayer,
  uniqueSuffix,
} from "./fixtures/helpers";
import type { McpClient } from "./fixtures/mcpClient";
import { expect, test } from "./fixtures/test";

const WITHIN = { timeout: 6_000, intervals: [250] };

/** Whether a read in `worldId` is refused, by HTTP or by the tool. */
async function refused(client: McpClient, worldId: string): Promise<boolean> {
  try {
    const result = await client.callTool("world", { id: worldId });
    return result.isError === true;
  } catch {
    return true;
  }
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
  const result = await graphql<{ errors?: { message: string }[] }>(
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
  if (result.errors) throw new Error(JSON.stringify(result.errors));
}

const GM_DEFAULTS = {
  playersConnect: false,
  playersWrite: false,
  gameMastersConnect: true,
  gmCharacterWrite: false,
};

test("a Game Master connects a client through consent, sees it listed, and revokes it", async ({
  page,
  browser,
}) => {
  test.setTimeout(120_000);
  await switchAssistantsOn(browser);
  const worldName = `Assistant Connect ${uniqueSuffix()}`;
  const worldId = await registerAndCreateWorld(
    page,
    worldName,
    "e2eassistconn",
  );

  const { client, tokens } = await connectThroughConsent(
    page,
    worldName,
    "As Game Master",
    "world:read lore:write",
  );
  expect(tokens.scope).toBe("lore:write world:read");

  const names = (await client.listTools()).map((t) => t.name);
  expect(names).toContain("world");
  expect(names).toContain("createLoreEntry");
  expect(names).not.toContain("createItem");
  expect(names).not.toContain("createAbility");
  const item = await client.callTool("createItem", { input: {} });
  expect(item.isError).toBe(true);
  expect(item.content[0]?.text).toBe("unknown tool: createItem");
  expect(await refused(client, worldId)).toBe(false);

  // Spec 114: the old address lands on the Connections page's section.
  await page.goto("/settings/assistants");
  await expect(page).toHaveURL(/\/settings\/connections#assistants$/);
  const listed = page.getByTestId("assistant-connection");
  await expect(listed).toHaveCount(1);
  await expect(listed).toContainText("E2E Assistant");
  await listed.getByTestId("assistant-details-toggle").click();
  await expect(listed).toContainText(worldName);

  page.once("dialog", (dialog) => void dialog.accept());
  await listed.getByTestId("assistant-revoke").click();
  await expect(page.getByTestId("assistants-none")).toBeVisible();
  await expect.poll(() => refused(client, worldId), WITHIN).toBe(true);
});

test("declining sends the client back with access_denied", async ({
  page,
  browser,
}) => {
  test.setTimeout(90_000);
  await switchAssistantsOn(browser);
  const worldName = `Assistant Decline ${uniqueSuffix()}`;
  await registerAndCreateWorld(page, worldName, "e2eassistdecl");
  const oauth = await registerOAuthClient(page);
  const flow = await beginAuthorise(page, oauth, "world:read");
  await expect(page.getByTestId("consent-client")).toHaveText("E2E Assistant");
  await expect(page.getByTestId("consent-redirect-host")).toHaveText(
    "127.0.0.1",
  );
  await page.getByTestId("consent-decline").click();
  const back = await flow.returned();
  expect(back.searchParams.get("error")).toBe("access_denied");
  expect(back.searchParams.get("state")).toBe("e2e-state");
});

test("players connect only while the Game Master allows it, and Game Masters' assistants answer to a co-GM", async ({
  page,
  browser,
}) => {
  test.setTimeout(180_000);
  await switchAssistantsOn(browser);
  const worldName = `Assistant Table ${uniqueSuffix()}`;
  const worldId = await registerAndCreateWorld(page, worldName, "e2eassisttbl");
  const player = await inviteAndJoinAsPlayer(browser, page, worldId);
  await seatPlayer(page, player, worldId, "Wren");
  try {
    // Off by default: the player's consent page does not offer the world.
    const early = await registerOAuthClient(player);
    await beginAuthorise(player, early, "world:read");
    await expect(player.getByTestId("consent-no-worlds")).toBeVisible();

    await setCapabilities(page, worldId, {
      ...GM_DEFAULTS,
      playersConnect: true,
    });
    const { client: players } = await connectThroughConsent(
      player,
      worldName,
      "As Wren",
      "world:read",
    );
    const { client: gms } = await connectThroughConsent(
      page,
      worldName,
      "As Game Master",
      "world:read",
    );
    expect(await refused(players, worldId)).toBe(false);

    await setCapabilities(page, worldId, GM_DEFAULTS);
    await expect.poll(() => refused(players, worldId), WITHIN).toBe(true);
    expect(await refused(gms, worldId)).toBe(false);

    // A co-Game Master turns Game Masters' assistants off.
    const me = await graphql<{ data: { me: { id: string } } }>(
      player,
      `
        {
          me {
            id
          }
        }
      `,
      {},
    );
    const promoted = await graphql<{ errors?: { message: string }[] }>(
      page,
      `
        mutation ($input: UpdateMemberRoleInput!) {
          updateMemberRole(input: $input) {
            role
          }
        }
      `,
      { input: { worldId, userId: me.data.me.id, role: "GM" } },
    );
    expect(promoted.errors).toBeUndefined();
    await setCapabilities(player, worldId, {
      ...GM_DEFAULTS,
      gameMastersConnect: false,
    });
    await expect.poll(() => refused(gms, worldId), WITHIN).toBe(true);
  } finally {
    await player.context().close();
  }
});
