import type { Browser } from "@playwright/test";
import { openAdminPage, readSetting, writeSetting } from "./fixtures/admin";
import { createNpcViaCompendium } from "./fixtures/content";
import { sql } from "./fixtures/library-deltas";
import { expect, test, type Page } from "./fixtures/test";
import {
  freshCredentials,
  graphql,
  registerAndCreateWorld,
  uniqueSuffix,
} from "./fixtures/helpers";

/**
 * Spec 123 US4 and US5: a Game Master invites a member of the world's
 * Discord server from the world's Connections page, offering a character;
 * the member follows the button's link, makes an account where the
 * instance allows it (FR-041a), joins, and lands on the claim screen with
 * the offered character first and selected. The link works once. The Game
 * Master also sets the role-loss choice and role limits there.
 *
 * The companion is not running: its state row is written as it writes it,
 * and the direct message is read from the queue it reads.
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

function snowflake(): string {
  return `1${String(Date.now()).padStart(13, "0")}${Math.floor(
    Math.random() * 1e4,
  )
    .toString()
    .padStart(4, "0")}`;
}

/** A claimable player character, as a Game Master prepares one. */
async function openCharacter(
  gm: Page,
  worldId: string,
  label: string,
): Promise<string> {
  const actorId = await createNpcViaCompendium(gm, worldId, label);
  await gm.goto(`/world/${worldId}/actor/${actorId}/edit`);
  await gm.getByLabel(/this is a player character/i).check();
  await gm.getByRole("button", { name: "Save" }).click();
  await expect(gm.getByText(/^saved\.?$/i)).toBeVisible({ timeout: 10_000 });
  await gm.goto(`/world/${worldId}/actor/${actorId}/view`);
  const available = gm
    .getByTestId("actor-claim-block")
    .locator('input[type="checkbox"]');
  await available.click();
  await expect(available).toBeChecked({ timeout: 10_000 });
  return actorId;
}

test.describe("Spec 123 US4, US5: inviting through Discord", () => {
  test.describe.configure({ mode: "serial" });
  const FLAG = "feature.discord_companion";
  let admin: Page;
  let original: string | null = null;
  let fixed = false;

  test.beforeAll(async ({ browser }: { browser: Browser }) => {
    admin = await openAdminPage(browser);
    const found = await readSetting(admin, FLAG);
    fixed = found.source === "ENVIRONMENT";
    original = found.source === "INSTANCE" ? found.value : null;
    test.skip(fixed, "the Discord flag is fixed by the environment");
    await writeSetting(admin, FLAG, "true");
  });

  test.afterAll(async () => {
    if (!admin) return;
    if (!fixed) await writeSetting(admin, FLAG, original);
    await admin.context().close();
  });

  test("a Game Master invites a member with a character; the member joins once and lands on it", async ({
    page,
    browser,
  }) => {
    const worldName = `E2E Discord invite ${uniqueSuffix()}`;
    const worldId = await registerAndCreateWorld(page, worldName);
    const { me } = await gql<{ me: { id: string } }>(
      page,
      `query { me { id } }`,
      {},
    );
    const [gmDiscord, guildId, channelId, kalas, outsider, party] = [
      snowflake(),
      snowflake(),
      snowflake(),
      snowflake(),
      snowflake(),
      snowflake(),
    ];
    sql(
      `INSERT INTO discord_links (user_id, discord_user_id, display_name)
       VALUES ('${me.id}', '${gmDiscord}', 'GM');
       INSERT INTO discord_companion_state (id, last_seen_at, guilds)
       VALUES (1, now(), '[]'::jsonb) ON CONFLICT (id) DO NOTHING;
       UPDATE discord_companion_state SET last_seen_at = now(),
         guilds = guilds || jsonb_build_array(jsonb_build_object(
           'id', '${guildId}', 'name', 'Crypt Crawlers',
           'channels', jsonb_build_array(jsonb_build_object('id', '${channelId}', 'name', 'table')),
           'linked_members', jsonb_build_array('${gmDiscord}'),
           'roles', jsonb_build_array(jsonb_build_object('id', '${party}', 'name', 'Party')),
           'members', jsonb_build_array(
             jsonb_build_object('id', '${kalas}', 'name', 'Kalas', 'role_ids', jsonb_build_array('${party}')),
             jsonb_build_object('id', '${outsider}', 'name', 'Outsider', 'role_ids', jsonb_build_array()))))
       WHERE id = 1;`,
    );
    await gql(
      page,
      `mutation ($worldId: UUID!, $guildId: String!, $channelId: String!) {
        registerDiscordServer(worldId: $worldId, guildId: $guildId, channelId: $channelId) { worldId }
      }`,
      { worldId, guildId, channelId },
    );
    const heroLabel = `Hero ${uniqueSuffix()}`;
    const heroId = await openCharacter(page, worldId, heroLabel);
    const otherLabel = `Other ${uniqueSuffix()}`;
    await openCharacter(page, worldId, otherLabel);

    await page.goto(`/world/${worldId}/settings/connections#discord`);
    const card = page.getByTestId("world-discord");
    await expect(card.getByTestId("discord-registration")).toBeVisible({
      timeout: 15_000,
    });

    // The role-loss choice, kept.
    const loss = card.getByTestId("discord-role-loss");
    await expect(loss).toHaveValue("TELL");
    await loss.selectOption("REMOVE");
    await expect(card.getByTestId("discord-role-loss-saved")).toBeVisible();
    await page.reload();
    await expect(page.getByTestId("discord-role-loss")).toHaveValue("REMOVE", {
      timeout: 15_000,
    });

    // A role limit: only Party's holders are offered.
    const limits = page.getByTestId("discord-role-limits");
    await limits.getByTestId("discord-role-limit-role").selectOption(party);
    await limits
      .getByTestId("discord-role-limit-grants")
      .selectOption("TRUSTED_PLAYER");
    await limits.getByTestId("discord-role-limit-self-join").check();
    await limits.getByTestId("discord-role-limit-add").click();
    const row = limits.getByTestId("discord-role-limit-row");
    await expect(row).toHaveCount(1);
    await expect(row).toContainText("Party");
    await expect(row).toContainText("Trusted Player");
    await expect(row).toContainText("may join by themselves");

    // Invite through Discord.
    await page.getByTestId("discord-invite-open").click();
    const form = page.getByTestId("discord-invite-form");
    const memberPicker = form.getByTestId("discord-invite-member");
    await expect(
      memberPicker.locator("option", { hasText: "Kalas" }),
    ).toHaveCount(1);
    await expect(
      memberPicker.locator("option", { hasText: "Outsider" }),
    ).toHaveCount(0);
    await memberPicker.selectOption(kalas);
    await form.getByTestId("discord-invite-character").selectOption(heroId);
    await form.getByTestId("discord-invite-send").click();
    const link = page.getByTestId("discord-invite-link");
    await expect(link).toBeVisible();
    const href = (await link.inputValue()).trim();
    expect(href).toMatch(/\/join\/discord\/[A-Za-z0-9_-]{32,}$/);
    const path = new URL(href, page.url()).pathname;

    const sent = page.getByTestId("discord-invites-sent");
    await expect(sent.getByTestId("discord-invite-row")).toHaveCount(1);
    await expect(sent.getByTestId("discord-invite-row")).toContainText("Kalas");
    await expect(sent.getByTestId("discord-invite-row")).toContainText(
      heroLabel,
    );
    expect(
      sql(
        `SELECT count(*) FROM discord_posts WHERE kind = 'invite' AND recipient_discord_user_id = '${kalas}';`,
      ),
    ).toBe("1");

    // The member: a new person on an instance open to sign-up may make an
    // account from the invite (FR-041a), unlike from a world link.
    const memberContext = await browser.newContext();
    const member = await memberContext.newPage();
    await member.goto(path);
    await member.waitForURL(/\/login\?returnTo=/, { timeout: 15_000 });
    await expect(member.getByTestId("world-link-sign-in-notice")).toHaveCount(
      0,
    );
    const creds = freshCredentials("e2ediscordjoin");
    await member.goto(`/register?returnTo=${encodeURIComponent(path)}`);
    await member.locator("#register-username").fill(creds.username);
    await member.locator("#register-email").fill(creds.email);
    await member.locator("#register-password").fill(creds.password);
    await member
      .locator("#register-password-confirmation")
      .fill(creds.password);
    await member.getByRole("button", { name: "Create account" }).click();
    await member.waitForURL(new RegExp(`${path}$`), { timeout: 15_000 });

    const join = member.getByTestId("discord-join");
    await expect(join).toContainText(worldName, { timeout: 15_000 });
    await expect(join).toContainText(heroLabel);
    await expect(join).toContainText("Trusted Player");
    await join.getByRole("button", { name: "Join" }).click();
    await expect(member.getByTestId("discord-join-link-offer")).toBeVisible({
      timeout: 15_000,
    });
    await member.getByTestId("discord-join-continue").click();
    await member.waitForURL(
      new RegExp(`/world/${worldId}/actor-select\\?offered=${heroId}$`),
      { timeout: 15_000 },
    );
    const rows = member.getByTestId("available-actor-row");
    await expect(rows.first()).toContainText(heroLabel, { timeout: 15_000 });
    await expect(rows.first()).toHaveAttribute("data-offered", "true");

    // Used: nobody else gets in with it.
    const secondContext = await browser.newContext();
    const second = await secondContext.newPage();
    const secondCreds = freshCredentials("e2ediscordlate");
    await second.goto(`/register?returnTo=${encodeURIComponent(path)}`);
    await second.locator("#register-username").fill(secondCreds.username);
    await second.locator("#register-email").fill(secondCreds.email);
    await second.locator("#register-password").fill(secondCreds.password);
    await second
      .locator("#register-password-confirmation")
      .fill(secondCreds.password);
    await second.getByRole("button", { name: "Create account" }).click();
    await second.waitForURL(new RegExp(`${path}$`), { timeout: 15_000 });
    await expect(second.getByTestId("discord-join-refused")).toContainText(
      "already been used",
      { timeout: 15_000 },
    );

    // The Game Master sees it used, by whom.
    await page.reload();
    await expect(
      page
        .getByTestId("discord-invites-sent")
        .getByTestId("discord-invite-row"),
    ).toContainText(creds.username, { timeout: 15_000 });

    await memberContext.close();
    await secondContext.close();
  });
});
