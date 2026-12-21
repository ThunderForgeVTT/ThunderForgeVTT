import { expect, test, type Page } from "./fixtures/test";
import {
  graphql,
  inviteAndJoinAsPlayer,
  registerAndCreateWorld,
  uniqueSuffix,
} from "./fixtures/helpers";

/**
 * Spec 123 US3 (FR-035): the world's Connections page.
 *
 * Each world has a Connections page in its settings, offered to its Game
 * Masters, holding its links to the outside. The lore repository and the
 * authoring tool grants moved there from the system settings, each keeping
 * its own rule: the lore repository is the Owner's, the grants any Game
 * Master's. Their old addresses lead to the new place.
 *
 * The Discord section (T032) is not covered here yet: it is built with the
 * companion and its states join this spec then.
 */

type Answer<T> = { data?: T; errors?: { message: string }[] };

async function gql<T>(
  page: Page,
  query: string,
  variables: Record<string, unknown>,
): Promise<T> {
  const res = await graphql<Answer<T>>(page, query, variables);
  if (res.errors?.length || !res.data) {
    throw new Error(`GraphQL failed: ${JSON.stringify(res.errors ?? res)}`);
  }
  return res.data;
}

async function userIdOf(page: Page): Promise<string> {
  return (await gql<{ me: { id: string } }>(page, `query { me { id } }`, {})).me
    .id;
}

async function memberIdOf(
  gm: Page,
  worldId: string,
  userId: string,
): Promise<string> {
  const { worldMembers } = await gql<{
    worldMembers: { id: string; userId: string }[];
  }>(
    gm,
    `query ($worldId: UUID!) { worldMembers(worldId: $worldId) { id userId } }`,
    { worldId },
  );
  const member = worldMembers.find((entry) => entry.userId === userId);
  if (!member) throw new Error(`${userId} is not a member of ${worldId}`);
  return member.id;
}

/** Make a member a Game Master, as the Owner. */
async function makeGameMaster(
  owner: Page,
  worldId: string,
  member: Page,
): Promise<void> {
  const userId = await userIdOf(member);
  await gql(
    owner,
    `mutation ($input: UpdateMemberRoleInput!) {
      updateMemberRole(input: $input) { id role }
    }`,
    { input: { worldId, userId, role: "GM" } },
  );
}

test.describe("Spec 123 US3: the world's Connections page", () => {
  test("a Game Master opens it from the world's navigation, and the cards left the system settings", async ({
    page,
  }) => {
    const worldId = await registerAndCreateWorld(
      page,
      `E2E Connections ${uniqueSuffix()}`,
    );

    await page.goto(`/world/${worldId}/settings/system`);
    const settings = page.getByTestId("world-system-settings-page");
    await expect(settings).toBeVisible({ timeout: 15_000 });
    // The assistant policy stays in the world's settings; the lore
    // repository and the authoring tool grants are no longer there. Scoped
    // to the settings section: the home is one scrolling page, so the
    // Connections section beside it may already be loaded.
    await expect(settings.getByTestId("assistants-card")).toBeVisible();
    await expect(settings.getByTestId("lore-repository-card")).toHaveCount(0);
    await expect(
      settings.getByTestId("authoring-tool-grants-card"),
    ).toHaveCount(0);

    await page.getByTestId("world-nav-connections").click();
    await expect(page).toHaveURL(
      new RegExp(`/world/${worldId}/settings/connections$`),
    );
    await expect(page.getByTestId("world-connections-page")).toBeVisible({
      timeout: 15_000,
    });
    await expect(
      page.getByTestId("world-connections-lore-repository"),
    ).toBeVisible();
    await expect(page.getByTestId("lore-repository-card")).toBeVisible();
    await expect(
      page.getByTestId("world-connections-authoring-tools"),
    ).toBeVisible();
    await expect(page.getByTestId("authoring-tool-grants-card")).toBeVisible();
  });

  test("the Owner sees the lore repository, a Game Master who is not the Owner does not, and a player is not offered the page", async ({
    browser,
    page,
  }) => {
    const worldId = await registerAndCreateWorld(
      page,
      `E2E Connections Roles ${uniqueSuffix()}`,
    );
    const gm = await inviteAndJoinAsPlayer(browser, page, worldId, "e2econngm");
    const player = await inviteAndJoinAsPlayer(
      browser,
      page,
      worldId,
      "e2econnplayer",
    );

    try {
      await makeGameMaster(page, worldId, gm);

      await test.step("the Owner sees both sections", async () => {
        await page.goto(`/world/${worldId}/settings/connections`);
        await expect(page.getByTestId("lore-repository-card")).toBeVisible({
          timeout: 15_000,
        });
        await expect(
          page.getByTestId("authoring-tool-grants-card"),
        ).toBeVisible();
      });

      await test.step("a Game Master who is not the Owner sees the grants only", async () => {
        await gm.goto(`/world/${worldId}/settings/connections`);
        await expect(gm.getByTestId("world-connections-page")).toBeVisible({
          timeout: 15_000,
        });
        await expect(
          gm.getByTestId("authoring-tool-grants-card"),
        ).toBeVisible();
        await expect(gm.getByTestId("lore-repository-card")).toHaveCount(0);
        await expect(
          gm.getByTestId("world-connections-lore-repository"),
        ).toHaveCount(0);
      });

      await test.step("a player is not offered it", async () => {
        await player.goto(`/world/${worldId}`);
        await expect(player.getByTestId("world-nav-character")).toBeVisible({
          timeout: 15_000,
        });
        await expect(player.getByTestId("world-nav-connections")).toHaveCount(
          0,
        );
        await player.goto(`/world/${worldId}/settings/connections`);
        await expect(player.getByTestId("world-nav-character")).toBeVisible({
          timeout: 15_000,
        });
        await expect(player.getByTestId("world-connections-page")).toHaveCount(
          0,
        );
        await expect(player.getByTestId("lore-repository-card")).toHaveCount(0);
        await expect(
          player.getByTestId("authoring-tool-grants-card"),
        ).toHaveCount(0);
      });
    } finally {
      await gm.context().close();
      await player.context().close();
    }
  });

  test("a Game Master hands a player a map tool there, and the server holds it", async ({
    browser,
    page,
  }) => {
    const worldId = await registerAndCreateWorld(
      page,
      `E2E Connections Grants ${uniqueSuffix()}`,
    );
    const player = await inviteAndJoinAsPlayer(
      browser,
      page,
      worldId,
      "e2econngrant",
    );

    try {
      const memberId = await memberIdOf(page, worldId, await userIdOf(player));
      const grantsOf = async () =>
        (
          await gql<{
            authoringToolGrants: { worldMemberId: string; tools: string[] }[];
          }>(
            page,
            `query ($worldId: UUID!) {
              authoringToolGrants(worldId: $worldId) { worldMemberId tools }
            }`,
            { worldId },
          )
        ).authoringToolGrants.find((entry) => entry.worldMemberId === memberId)
          ?.tools ?? [];

      await page.goto(`/world/${worldId}/settings/connections`);
      const toggle = page.getByTestId(
        `authoring-tool-toggle-${memberId}-walls`,
      );
      await expect(toggle).toBeVisible({ timeout: 15_000 });
      await expect(toggle).not.toBeChecked();

      // The card shows the server's answer, not the click (a grant is never
      // guessed), so wait for it to settle rather than `check()`.
      await toggle.click();
      await expect(toggle).toBeChecked();
      await expect(toggle).toBeEnabled();
      await expect.poll(grantsOf).toContain("walls");

      await toggle.click();
      await expect(toggle).not.toBeChecked();
      await expect(toggle).toBeEnabled();
      await expect.poll(grantsOf).not.toContain("walls");
    } finally {
      await player.context().close();
    }
  });

  for (const anchor of ["lore-repository", "authoring-tools"]) {
    test(`the old settings/system#${anchor} address lands on the Connections page`, async ({
      page,
    }) => {
      const worldId = await registerAndCreateWorld(
        page,
        `E2E Connections ${anchor} ${uniqueSuffix()}`,
      );

      await page.goto(`/world/${worldId}/settings/system#${anchor}`);
      await expect(page).toHaveURL(
        new RegExp(`/world/${worldId}/settings/connections#${anchor}$`),
        { timeout: 15_000 },
      );
      await expect(
        page.getByTestId(`world-connections-${anchor}`),
      ).toBeInViewport({ timeout: 15_000 });
    });
  }
});
