/**
 * Spec 123 US6 (T019): the Discord section of the account's Connections
 * page. Shown only while `feature.discord_companion` is on; linked or not;
 * unlinking. Linking itself is Discord's consent screen, which a test cannot
 * reach: the link row is written as the callback would write it.
 */
import type { Browser, Page } from "@playwright/test";

import { openAdminPage, readSetting, writeSetting } from "./fixtures/admin";
import { freshCredentials, register, uniqueSuffix } from "./fixtures/helpers";
import { sql } from "./fixtures/library-deltas";
import { expect, test } from "./fixtures/test";

const DISCORD = "feature.discord_companion";

let admin: Page;
let original: string | null = null;
let fixed = false;

async function setFlag(on: boolean): Promise<void> {
  const result = await writeSetting(admin, DISCORD, on ? "true" : "false");
  if (result.errors?.length) {
    throw new Error(`${DISCORD}: ${JSON.stringify(result.errors)}`);
  }
}

/** A fresh person with a world (the welcome page asks for one). */
async function person(page: Page): Promise<string> {
  const creds = freshCredentials("e2edisc");
  await register(page, creds);
  await page.waitForURL(/\/worlds\/create$/, { timeout: 15_000 });
  await page.locator("#world-name").fill(`Discord ${uniqueSuffix()}`);
  await page.getByRole("button", { name: /create world/i }).click();
  await page.waitForURL(/\/world\/[^/]+$/, { timeout: 15_000 });
  return creds.username;
}

/** A Discord id no other test uses. */
function snowflake(): string {
  return `1${String(Date.now()).padStart(13, "0")}${Math.floor(
    Math.random() * 1e4,
  )
    .toString()
    .padStart(4, "0")}`;
}

test.describe.configure({ mode: "serial" });

test.beforeAll(async ({ browser }: { browser: Browser }) => {
  admin = await openAdminPage(browser);
  const found = await readSetting(admin, DISCORD);
  fixed = found.source === "ENVIRONMENT";
  original = found.source === "INSTANCE" ? found.value : null;
  test.skip(fixed, "feature.discord_companion is fixed by the environment");
});

test.afterAll(async () => {
  if (!admin) return;
  if (!fixed) await writeSetting(admin, DISCORD, original);
  await admin.context().close();
});

test("the Discord section shows only while the feature is on", async ({
  page,
}) => {
  await setFlag(false);
  await person(page);
  await page.goto("/settings/connections");
  await expect(page.getByTestId("connections-page")).toBeVisible();
  await expect(page.getByTestId("connections-nav-discord")).toHaveCount(0);

  await setFlag(true);
  // Only the hash differs, so goto alone stays on the same document and the
  // page keeps the flag it read while it was off.
  await page.goto("/settings/connections#discord");
  await page.reload();
  const section = page.getByTestId("connections-section-discord");
  await expect(section).toBeVisible();
  await expect(page.getByTestId("connections-status-discord")).toHaveAttribute(
    "data-state",
    "not_set",
  );
  const link = section.getByTestId("discord-link");
  await expect(link).toHaveText("Link Discord");
  await expect(link).toHaveAttribute(
    "href",
    "/api/settings/connections/discord/link",
  );
});

test("a linked account shows its name, and unlinking removes it", async ({
  page,
}) => {
  await setFlag(true);
  const username = await person(page);
  const discordId = snowflake();
  sql(
    `INSERT INTO discord_links (user_id, discord_user_id, display_name)
     SELECT id, '${discordId}', 'Mira the Bold' FROM users WHERE username = '${username}';`,
  );

  await page.goto("/settings/connections?discord=linked#discord");
  const section = page.getByTestId("connections-section-discord");
  await expect(section.getByTestId("discord-link-result")).toHaveText(
    "Your Discord account is linked.",
  );
  await expect(section.getByTestId("discord-linked")).toContainText(
    "Mira the Bold",
  );
  await expect(page.getByTestId("connections-status-discord")).toHaveAttribute(
    "data-state",
    "connected",
  );

  page.once("dialog", (dialog) => void dialog.accept());
  await section.getByTestId("discord-unlink").click();
  await expect(section.getByTestId("discord-link")).toBeVisible();
  expect(
    sql(
      `SELECT count(*) FROM discord_links WHERE discord_user_id = '${discordId}';`,
    ),
  ).toBe("0");
});

test("a Discord account someone else linked is refused, and the page says so", async ({
  page,
}) => {
  await setFlag(true);
  await person(page);
  await page.goto("/settings/connections?discord=taken#discord");
  await expect(page.getByTestId("discord-link-result")).toHaveText(
    "That Discord account is already linked to another ThunderForge account.",
  );
});
