import type { Browser } from "@playwright/test";
import { openAdminPage, readSetting, writeSetting } from "./fixtures/admin";
import { sql } from "./fixtures/library-deltas";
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
 * The Discord section (US2, T032): shown only with the feature on; a
 * server's id checked; the companion invited; a channel chosen and the world
 * registered; broken; unregistered. The companion is not running here: its
 * state row is written as it would write it.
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

test.describe("Spec 123 US2: the world's Discord section", () => {
  test.describe.configure({ mode: "serial" });
  const FLAG = "feature.discord_companion";
  const CLIENT_ID = "discord.client_id";
  let admin: Page;
  const originals = new Map<string, string | null>();
  let fixed = false;

  test.beforeAll(async ({ browser }: { browser: Browser }) => {
    admin = await openAdminPage(browser);
    for (const key of [FLAG, CLIENT_ID]) {
      const found = await readSetting(admin, key);
      if (found.source === "ENVIRONMENT") fixed = true;
      originals.set(key, found.source === "INSTANCE" ? found.value : null);
    }
    test.skip(fixed, "a Discord setting is fixed by the environment");
    await writeSetting(admin, CLIENT_ID, "123456789012345678");
  });

  test.afterAll(async () => {
    if (!admin) return;
    if (!fixed) {
      for (const [key, value] of originals) {
        await writeSetting(admin, key, value);
      }
    }
    await admin.context().close();
  });

  function snowflake(): string {
    return `1${String(Date.now()).padStart(13, "0")}${Math.floor(
      Math.random() * 1e4,
    )
      .toString()
      .padStart(4, "0")}`;
  }

  test("hidden while the feature is off", async ({ page }) => {
    await writeSetting(admin, FLAG, "false");
    const worldId = await registerAndCreateWorld(
      page,
      `E2E Discord off ${uniqueSuffix()}`,
    );
    await page.goto(`/world/${worldId}/settings/connections`);
    await expect(page.getByTestId("world-connections-page")).toBeVisible({
      timeout: 15_000,
    });
    await expect(page.getByTestId("world-connections-discord")).toHaveCount(0);
  });

  test("a Game Master invites the companion, registers in a channel, sees it broken, and unregisters", async ({
    page,
  }) => {
    await writeSetting(admin, FLAG, "true");
    const worldId = await registerAndCreateWorld(
      page,
      `E2E Discord ${uniqueSuffix()}`,
    );
    const userId = await userIdOf(page);
    const discordId = snowflake();
    const guildId = snowflake();
    const channelId = snowflake();

    await page.goto(`/world/${worldId}/settings/connections#discord`);
    const card = page.getByTestId("world-discord");
    await expect(card).toBeVisible({ timeout: 15_000 });
    await expect(card.getByTestId("discord-not-linked")).toBeVisible();

    // A server's id is checked before it is asked about.
    const serverId = card.getByTestId("discord-server-id");
    await serverId.fill("not-an-id");
    await expect(card.getByTestId("discord-server-check")).toBeDisabled();
    await serverId.fill(guildId);
    await card.getByTestId("discord-server-check").click();
    const invite = card.getByTestId("discord-invite");
    await expect(invite).toHaveText("Invite to your server");
    await expect(invite).toHaveAttribute(
      "href",
      new RegExp(`client_id=123456789012345678.*guild_id=${guildId}`),
    );

    // Linked, and the companion now in the server with them as a member.
    sql(
      `INSERT INTO discord_links (user_id, discord_user_id, display_name)
       VALUES ('${userId}', '${discordId}', 'Mira');
       INSERT INTO discord_companion_state (id, last_seen_at, guilds)
       VALUES (1, now(), '[]'::jsonb) ON CONFLICT (id) DO NOTHING;
       UPDATE discord_companion_state SET last_seen_at = now(),
         guilds = guilds || jsonb_build_array(jsonb_build_object(
           'id', '${guildId}', 'name', 'Crypt Crawlers',
           'channels', jsonb_build_array(jsonb_build_object('id', '${channelId}', 'name', 'table')),
           'linked_members', jsonb_build_array('${discordId}')))
       WHERE id = 1;`,
    );
    await page.getByRole("button", { name: "Check again" }).click();
    const choose = card.getByTestId("discord-choose-channel");
    await expect(choose).toBeVisible();
    await expect(choose.getByTestId("discord-everyone-sees")).toContainText(
      "Everyone who can read the channel",
    );
    await choose.getByTestId("discord-channel").selectOption(channelId);
    await choose.getByTestId("discord-register").click();

    const registration = card.getByTestId("discord-registration");
    await expect(registration).toContainText("Crypt Crawlers");
    await expect(registration).toContainText("#table");
    expect(
      sql(`SELECT count(*) FROM discord_posts WHERE world_id = '${worldId}';`),
    ).toBe("1");

    // Broken: posting stopped, said why.
    sql(
      `UPDATE discord_registrations SET state = 'broken', broken_reason = 'channel_gone'
       WHERE world_id = '${worldId}';`,
    );
    await page.reload();
    await expect(page.getByTestId("discord-registration")).toContainText(
      "the channel was deleted",
      { timeout: 15_000 },
    );

    page.once("dialog", (dialog) => void dialog.accept());
    await page.getByTestId("discord-unregister").click();
    await expect(page.getByTestId("discord-last-unregistered")).toContainText(
      "This world was unregistered",
    );
    await expect(page.getByTestId("discord-registration")).toHaveCount(0);
  });
});
