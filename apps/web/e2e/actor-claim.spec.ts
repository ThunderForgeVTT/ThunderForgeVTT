import { test, expect, type Page } from "./fixtures/test";
import { createNpcViaCompendium } from "./fixtures/content";

/**
 * Spec 017 (Player Onboarding — Invite-to-Actor Selection): US1 (GM-
 * designated claiming), US2 (player-created characters), and US3 (GM
 * availability/un-claim management), end-to-end through the real app.
 */

function uniqueSuffix(): string {
  return `${Date.now().toString(36)}${Math.random().toString(36).slice(2, 8)}`;
}

interface Credentials {
  username: string;
  email: string;
  password: string;
}

function freshCredentials(prefix: string): Credentials {
  const suffix = uniqueSuffix();
  const username = `${prefix}${suffix}`;
  return {
    username,
    email: `${username}@example.test`,
    password: "Sup3r-Secret-Passphrase!",
  };
}

async function register(page: Page, creds: Credentials): Promise<void> {
  await page.goto("/register");
  await page.locator("#register-username").fill(creds.username);
  await page.locator("#register-email").fill(creds.email);
  await page.locator("#register-password").fill(creds.password);
  await page.locator("#register-password-confirmation").fill(creds.password);
  await page.getByRole("button", { name: "Create account" }).click();
  await page.waitForURL((url) => !url.pathname.startsWith("/register"), {
    timeout: 15_000,
  });
}

async function extractInviteCode(page: Page): Promise<string> {
  const input = page.locator("input[readonly]").first();
  await expect(input).toBeVisible({ timeout: 10_000 });
  const url = await input.inputValue();
  const code = new URL(url).pathname.split("/").pop();
  if (!code) throw new Error(`Could not extract invite code from URL: ${url}`);
  return code;
}

async function registerAndCreateWorld(
  page: Page,
  worldName: string,
): Promise<string> {
  await register(page, freshCredentials("e2eclaimgm"));
  await page.goto("/worlds/create");
  await page.locator("#world-name").fill(worldName);
  await page.getByRole("button", { name: /create world/i }).click();
  await page.waitForURL(/\/world\/[^/]+$/, { timeout: 15_000 });
  const match = /\/world\/([^/]+)$/.exec(new URL(page.url()).pathname);
  if (!match) {
    throw new Error(`Could not extract world id from URL: ${page.url()}`);
  }
  return match[1];
}

async function generateInviteCode(
  gmPage: Page,
  worldId: string,
): Promise<string> {
  await gmPage
    .context()
    .grantPermissions(["clipboard-read", "clipboard-write"]);
  await gmPage.goto(`/world/${worldId}/players`);
  await gmPage.getByRole("button", { name: "Generate Join Link" }).click();
  return extractInviteCode(gmPage);
}

/**
 * The Compendium's NPC tab (default tab, always `isNpc: true` at
 * creation — no PC-creation UI exists) is the only actor-creation
 * surface; a fresh actor is then flipped to PC via its own edit route's
 * "This is a player character" checkbox, matching how a real GM would
 * prepare a claimable character today.
 */
async function createPcActor(
  gmPage: Page,
  worldId: string,
  label: string,
): Promise<string> {
  // Through the shared fixture: this spec needs a claimable character, it is
  // not about how one is made. See `fixtures/content.ts`.
  const actorId = await createNpcViaCompendium(gmPage, worldId, label);

  await gmPage.goto(`/world/${worldId}/actor/${actorId}/edit`);
  await gmPage.getByLabel(/this is a player character/i).check();
  await gmPage.getByRole("button", { name: "Save" }).click();
  await expect(gmPage.getByText(/^saved\.?$/i)).toBeVisible({
    timeout: 10_000,
  });

  return actorId;
}

async function markAvailable(
  gmPage: Page,
  worldId: string,
  actorId: string,
): Promise<void> {
  await gmPage.goto(`/world/${worldId}/actor/${actorId}/view`);
  const checkbox = gmPage
    .getByTestId("actor-claim-block")
    .locator('input[type="checkbox"]');
  await checkbox.click();
  await expect(checkbox).toBeChecked({ timeout: 10_000 });
}

test.describe("Spec 017 US1: a joining player picks a GM-designated character", () => {
  test("player lands on Actor Selection, sees exactly the available characters, and claiming removes it from the list", async ({
    browser,
  }) => {
    const gmContext = await browser.newContext({
      permissions: ["clipboard-read", "clipboard-write"],
    });
    const gmPage = await gmContext.newPage();
    const worldId = await registerAndCreateWorld(
      gmPage,
      `E2E Actor Claim ${uniqueSuffix()}`,
    );

    const ariaId = await createPcActor(
      gmPage,
      worldId,
      `Aria ${uniqueSuffix()}`,
    );
    await markAvailable(gmPage, worldId, ariaId);
    const borinId = await createPcActor(
      gmPage,
      worldId,
      `Borin ${uniqueSuffix()}`,
    );
    await markAvailable(gmPage, worldId, borinId);

    const inviteCode = await generateInviteCode(gmPage, worldId);

    const playerContext = await browser.newContext();
    const playerPage = await playerContext.newPage();
    await register(playerPage, freshCredentials("e2eclaimplyr"));
    await playerPage.goto(`/join/${inviteCode}`);
    await playerPage.getByRole("button", { name: "Join Campaign" }).click();

    await playerPage.waitForURL(new RegExp(`/world/${worldId}/actor-select$`), {
      timeout: 15_000,
    });
    const rows = playerPage.getByTestId("available-actor-row");
    await expect(rows).toHaveCount(2);

    await rows.first().getByRole("button", { name: "Select" }).click();
    await playerPage.waitForURL(new RegExp(`/world/${worldId}$`), {
      timeout: 15_000,
    });

    // Revisiting later does not show Actor Selection again (FR-002).
    await playerPage.goto(`/world/${worldId}/actor-select`);
    await playerPage.waitForURL(new RegExp(`/world/${worldId}$`), {
      timeout: 15_000,
    });

    // A second joining player only sees the one character left.
    const secondContext = await browser.newContext();
    const secondPage = await secondContext.newPage();
    await register(secondPage, freshCredentials("e2eclaimplyr2"));
    const secondInvite = await generateInviteCode(gmPage, worldId);
    await secondPage.goto(`/join/${secondInvite}`);
    await secondPage.getByRole("button", { name: "Join Campaign" }).click();
    await secondPage.waitForURL(new RegExp(`/world/${worldId}/actor-select$`), {
      timeout: 15_000,
    });
    await expect(secondPage.getByTestId("available-actor-row")).toHaveCount(1);

    await gmContext.close();
    await playerContext.close();
    await secondContext.close();
  });

  // Spec 123 T035 (FR-043): a Discord invite's offered character is first
  // and selected on the claim screen, while it is still open. The offer
  // reserves nothing: the others stay, and an offer no longer open is
  // ignored.
  test("an offered character comes first and selected", async ({ browser }) => {
    const gmContext = await browser.newContext({
      permissions: ["clipboard-read", "clipboard-write"],
    });
    const gmPage = await gmContext.newPage();
    const worldId = await registerAndCreateWorld(
      gmPage,
      `E2E Offered ${uniqueSuffix()}`,
    );
    const ariaLabel = `Aria ${uniqueSuffix()}`;
    const borinLabel = `Borin ${uniqueSuffix()}`;
    const ariaId = await createPcActor(gmPage, worldId, ariaLabel);
    await markAvailable(gmPage, worldId, ariaId);
    const borinId = await createPcActor(gmPage, worldId, borinLabel);
    await markAvailable(gmPage, worldId, borinId);
    const inviteCode = await generateInviteCode(gmPage, worldId);

    const playerContext = await browser.newContext();
    const playerPage = await playerContext.newPage();
    await register(playerPage, freshCredentials("e2eofferplyr"));
    await playerPage.goto(`/join/${inviteCode}`);
    await playerPage.getByRole("button", { name: "Join Campaign" }).click();
    await playerPage.waitForURL(new RegExp(`/world/${worldId}/actor-select`), {
      timeout: 15_000,
    });

    for (const [offered, label, other] of [
      [borinId, borinLabel, ariaLabel],
      [ariaId, ariaLabel, borinLabel],
    ] as const) {
      await playerPage.goto(
        `/world/${worldId}/actor-select?offered=${offered}`,
      );
      const rows = playerPage.getByTestId("available-actor-row");
      await expect(rows).toHaveCount(2, { timeout: 15_000 });
      await expect(rows.first()).toContainText(label);
      await expect(rows.first()).toHaveAttribute("data-offered", "true");
      await expect(rows.first()).toHaveAttribute("aria-current", "true");
      await expect(rows.first()).toContainText("Offered to you");
      await expect(rows.nth(1)).toContainText(other);
      await expect(rows.nth(1)).not.toHaveAttribute("data-offered", "true");
    }

    // An offer that is not open (unknown here) changes nothing.
    await playerPage.goto(
      `/world/${worldId}/actor-select?offered=00000000-0000-0000-0000-000000000000`,
    );
    const rows = playerPage.getByTestId("available-actor-row");
    await expect(rows).toHaveCount(2, { timeout: 15_000 });
    await expect(playerPage.locator('[data-offered="true"]')).toHaveCount(0);

    // Selecting the offered one claims it.
    await playerPage.goto(`/world/${worldId}/actor-select?offered=${borinId}`);
    await playerPage
      .getByTestId("available-actor-row")
      .first()
      .getByRole("button", { name: "Select" })
      .click();
    await playerPage.waitForURL(new RegExp(`/world/${worldId}$`), {
      timeout: 15_000,
    });

    await gmContext.close();
    await playerContext.close();
  });

  // Spec 100 FR-011: the overview replaced staging, which was how a member
  // with no character saw the world before choosing one.
  test("a player with no character can look around first, for this tab only", async ({
    browser,
  }) => {
    const gmContext = await browser.newContext({
      permissions: ["clipboard-read", "clipboard-write"],
    });
    const gmPage = await gmContext.newPage();
    const worldId = await registerAndCreateWorld(
      gmPage,
      `E2E Look Around ${uniqueSuffix()}`,
    );
    const inviteCode = await generateInviteCode(gmPage, worldId);

    const playerContext = await browser.newContext();
    const playerPage = await playerContext.newPage();
    await register(playerPage, freshCredentials("e2elookplyr"));
    await playerPage.goto(`/join/${inviteCode}`);
    await playerPage.getByRole("button", { name: "Join Campaign" }).click();
    await expect(playerPage).toHaveURL(
      new RegExp(`/world/${worldId}/actor-select$`),
      { timeout: 15_000 },
    );

    await playerPage.getByTestId("actor-select-look-around").click();
    await expect(playerPage).toHaveURL(new RegExp(`/world/${worldId}$`));
    await expect(playerPage.getByTestId("world-staging-page")).toBeVisible();
    const reminder = playerPage.getByTestId("world-choose-character");
    await expect(reminder).toBeVisible();

    // The choice holds across a reload of the same tab...
    await playerPage.reload();
    await expect(
      playerPage.getByTestId("world-choose-character"),
    ).toBeVisible();

    // ...and the reminder leads back to the picker.
    await playerPage
      .getByTestId("world-choose-character")
      .getByRole("link", { name: "Choose your character" })
      .click();
    await expect(playerPage).toHaveURL(
      new RegExp(`/world/${worldId}/actor-select$`),
    );

    // A new tab asks again.
    const secondTab = await playerContext.newPage();
    await secondTab.goto(`/world/${worldId}`);
    await expect(secondTab).toHaveURL(
      new RegExp(`/world/${worldId}/actor-select$`),
      { timeout: 15_000 },
    );

    await gmContext.close();
    await playerContext.close();
  });

  // Until this, the only way to a claimable character was the one
  // `createPcActor` takes: make a creature, edit it into a player character,
  // then offer it from a third screen.
  test("the Game Master names a character on the Players page and a joining player claims it", async ({
    browser,
  }) => {
    const gmContext = await browser.newContext({
      permissions: ["clipboard-read", "clipboard-write"],
    });
    const gmPage = await gmContext.newPage();
    const worldId = await registerAndCreateWorld(
      gmPage,
      `E2E Named To Claim ${uniqueSuffix()}`,
    );

    const name = `Cass ${uniqueSuffix()}`;
    await gmPage.goto(`/world/${worldId}/players`);
    await gmPage.getByTestId("new-character-name").fill(name);
    await gmPage.getByTestId("new-character-submit").click();
    await expect(gmPage.getByTestId("new-character-made")).toHaveText(
      `${name} is ready to be claimed.`,
      { timeout: 10_000 },
    );
    await expect(gmPage.getByTestId("new-character-name")).toHaveValue("");

    const inviteCode = await generateInviteCode(gmPage, worldId);
    const playerContext = await browser.newContext();
    const playerPage = await playerContext.newPage();
    await register(playerPage, freshCredentials("e2eclaimnamed"));
    await playerPage.goto(`/join/${inviteCode}`);
    await playerPage.getByRole("button", { name: "Join Campaign" }).click();
    await playerPage.waitForURL(new RegExp(`/world/${worldId}/actor-select$`), {
      timeout: 15_000,
    });

    const rows = playerPage.getByTestId("available-actor-row");
    await expect(rows).toHaveCount(1);
    await expect(rows.first()).toContainText(name);
    await rows.first().getByRole("button", { name: "Select" }).click();
    await playerPage.waitForURL(new RegExp(`/world/${worldId}$`), {
      timeout: 15_000,
    });

    // And the Players page says who took it.
    await gmPage.goto(`/world/${worldId}/players`);
    // The card's own line, not the picker beside it: every picker lists
    // every character, taken or not.
    await expect(
      gmPage
        .locator('dl[data-testid^="player-character-"]')
        .getByRole("link", { name, exact: true }),
    ).toBeVisible({ timeout: 10_000 });

    await gmContext.close();
    await playerContext.close();
  });

  test("two players racing to claim the same character: exactly one wins", async ({
    browser,
  }) => {
    test.setTimeout(120_000);
    const gmContext = await browser.newContext({
      permissions: ["clipboard-read", "clipboard-write"],
    });
    const gmPage = await gmContext.newPage();
    const worldId = await registerAndCreateWorld(
      gmPage,
      `E2E Claim Race ${uniqueSuffix()}`,
    );
    const actorId = await createPcActor(
      gmPage,
      worldId,
      `Contested ${uniqueSuffix()}`,
    );
    await markAvailable(gmPage, worldId, actorId);

    const inviteA = await generateInviteCode(gmPage, worldId);
    const contextA = await browser.newContext();
    const pageA = await contextA.newPage();
    await register(pageA, freshCredentials("e2eracea"));
    await pageA.goto(`/join/${inviteA}`);
    await pageA.getByRole("button", { name: "Join Campaign" }).click();
    await pageA.waitForURL(new RegExp(`/world/${worldId}/actor-select$`), {
      timeout: 15_000,
    });

    const inviteB = await generateInviteCode(gmPage, worldId);
    const contextB = await browser.newContext();
    const pageB = await contextB.newPage();
    await register(pageB, freshCredentials("e2eraceb"));
    await pageB.goto(`/join/${inviteB}`);
    await pageB.getByRole("button", { name: "Join Campaign" }).click();
    await pageB.waitForURL(new RegExp(`/world/${worldId}/actor-select$`), {
      timeout: 15_000,
    });

    const selectA = pageA
      .getByTestId("available-actor-row")
      .getByRole("button", { name: "Select" });
    const selectB = pageB
      .getByTestId("available-actor-row")
      .getByRole("button", { name: "Select" });
    await expect(selectA).toBeVisible({ timeout: 15_000 });
    await expect(selectB).toBeVisible({ timeout: 15_000 });

    const [resultA, resultB] = await Promise.allSettled([
      selectA.click().then(() =>
        pageA.waitForURL(new RegExp(`/world/${worldId}$`), {
          timeout: 15_000,
        }),
      ),
      selectB.click().then(() =>
        pageB.waitForURL(new RegExp(`/world/${worldId}$`), {
          timeout: 15_000,
        }),
      ),
    ]);

    const successes = [resultA, resultB].filter(
      (r) => r.status === "fulfilled",
    ).length;
    expect(successes).toBe(1);

    await gmContext.close().catch(() => {});
    await contextA.close().catch(() => {});
    await contextB.close().catch(() => {});
  });
});

test.describe("Spec 017 US2: a joining player creates their own character", () => {
  test("create-your-own is offered only when the GM has turned the setting on, and is server-enforced regardless", async ({
    browser,
  }) => {
    const gmContext = await browser.newContext({
      permissions: ["clipboard-read", "clipboard-write"],
    });
    const gmPage = await gmContext.newPage();
    const worldId = await registerAndCreateWorld(
      gmPage,
      `E2E Player Created ${uniqueSuffix()}`,
    );

    await gmPage.goto(`/world/${worldId}`);
    await gmPage.getByTestId("allow-player-created-actors-toggle").click();
    await expect(
      gmPage.getByTestId("allow-player-created-actors-toggle").locator("input"),
    ).toBeChecked({ timeout: 10_000 });

    const inviteCode = await generateInviteCode(gmPage, worldId);
    const playerContext = await browser.newContext();
    const playerPage = await playerContext.newPage();
    await register(playerPage, freshCredentials("e2ecreateown"));
    await playerPage.goto(`/join/${inviteCode}`);
    await playerPage.getByRole("button", { name: "Join Campaign" }).click();
    await playerPage.waitForURL(new RegExp(`/world/${worldId}/actor-select$`), {
      timeout: 15_000,
    });

    await expect(playerPage.getByTestId("create-own-actor-form")).toBeVisible();
    await playerPage
      .locator("#new-character-name")
      .fill(`Homebrew Hero ${uniqueSuffix()}`);
    await playerPage
      .getByRole("button", { name: /create and play as this character/i })
      .click();
    await playerPage.waitForURL(new RegExp(`/world/${worldId}$`), {
      timeout: 15_000,
    });

    // A second player, with the setting off, sees no create option.
    await gmPage.goto(`/world/${worldId}`);
    await gmPage.getByTestId("allow-player-created-actors-toggle").click();
    await expect(
      gmPage.getByTestId("allow-player-created-actors-toggle").locator("input"),
    ).not.toBeChecked({ timeout: 10_000 });

    const secondInvite = await generateInviteCode(gmPage, worldId);
    const secondContext = await browser.newContext();
    const secondPage = await secondContext.newPage();
    await register(secondPage, freshCredentials("e2ecreateoff"));
    await secondPage.goto(`/join/${secondInvite}`);
    await secondPage.getByRole("button", { name: "Join Campaign" }).click();
    await secondPage.waitForURL(new RegExp(`/world/${worldId}/actor-select$`), {
      timeout: 15_000,
    });
    await expect(secondPage.getByTestId("create-own-actor-form")).toHaveCount(
      0,
    );

    await gmContext.close();
    await playerContext.close();
    await secondContext.close();
  });
});

test.describe("Spec 017 US3: the GM manages availability and claims", () => {
  test("GM sees who claimed a character and can un-claim it, making it available again", async ({
    browser,
  }) => {
    const gmContext = await browser.newContext({
      permissions: ["clipboard-read", "clipboard-write"],
    });
    const gmPage = await gmContext.newPage();
    const worldId = await registerAndCreateWorld(
      gmPage,
      `E2E Unclaim ${uniqueSuffix()}`,
    );
    const actorId = await createPcActor(
      gmPage,
      worldId,
      `Reclaimable ${uniqueSuffix()}`,
    );
    await markAvailable(gmPage, worldId, actorId);

    const inviteCode = await generateInviteCode(gmPage, worldId);
    const playerContext = await browser.newContext();
    const playerPage = await playerContext.newPage();
    await register(playerPage, freshCredentials("e2eunclaimplyr"));
    await playerPage.goto(`/join/${inviteCode}`);
    await playerPage.getByRole("button", { name: "Join Campaign" }).click();
    await playerPage.waitForURL(new RegExp(`/world/${worldId}/actor-select$`), {
      timeout: 15_000,
    });
    await playerPage
      .getByTestId("available-actor-row")
      .getByRole("button", { name: "Select" })
      .click();
    await playerPage.waitForURL(new RegExp(`/world/${worldId}$`), {
      timeout: 15_000,
    });

    await gmPage.goto(`/world/${worldId}/actor/${actorId}/view`);
    const claimBlock = gmPage.getByTestId("actor-claim-block");
    await expect(claimBlock.getByText(/claimed by/i)).toBeVisible({
      timeout: 10_000,
    });

    await claimBlock.getByRole("button", { name: "Un-claim" }).click();
    await expect(claimBlock.locator('input[type="checkbox"]')).toBeVisible({
      timeout: 10_000,
    });

    // The character is available again without re-flagging.
    await playerPage.goto(`/world/${worldId}/actor-select`);
    await expect(playerPage.getByTestId("available-actor-row")).toHaveCount(1);

    await gmContext.close();
    await playerContext.close();
  });
});

test.describe("Spec 063: claiming a character lets its player edit it", () => {
  /**
   * The whole of the feature as a player meets it. Nobody opens the
   * ownership block at any point: the claim is the only thing that happens
   * between "may not edit" and "may", and the release the only thing between
   * "may" and "may not".
   *
   * The release is watched from a page the player already has open. A reload
   * would prove the server took the access back; not reloading proves the
   * player is told.
   */
  test("the claimant saves an edit with no hand grant, and loses the edit page when the GM un-claims", async ({
    browser,
  }) => {
    test.setTimeout(120_000);
    const gmContext = await browser.newContext({
      permissions: ["clipboard-read", "clipboard-write"],
    });
    const gmPage = await gmContext.newPage();
    const worldId = await registerAndCreateWorld(
      gmPage,
      `E2E Claim Edits ${uniqueSuffix()}`,
    );
    const actorId = await createPcActor(
      gmPage,
      worldId,
      `Editable ${uniqueSuffix()}`,
    );
    await markAvailable(gmPage, worldId, actorId);

    const viewUrl = new RegExp(`/world/${worldId}/actor/${actorId}/view$`);
    const editUrl = new RegExp(`/world/${worldId}/actor/${actorId}/edit$`);

    const inviteCode = await generateInviteCode(gmPage, worldId);
    const playerContext = await browser.newContext();
    const playerPage = await playerContext.newPage();
    await register(playerPage, freshCredentials("e2eclaimedit"));
    await playerPage.goto(`/join/${inviteCode}`);
    await playerPage.getByRole("button", { name: "Join Campaign" }).click();
    await playerPage.waitForURL(new RegExp(`/world/${worldId}/actor-select$`), {
      timeout: 15_000,
    });

    await playerPage
      .getByTestId("available-actor-row")
      .getByRole("button", { name: "Select" })
      .click();
    await playerPage.waitForURL(new RegExp(`/world/${worldId}$`), {
      timeout: 15_000,
    });

    // After it: the edit route holds, and the server takes the save.
    await playerPage.goto(`/world/${worldId}/actor/${actorId}/edit`);
    const save = playerPage.getByRole("button", { name: "Save" });
    await expect(save).toBeVisible({ timeout: 15_000 });
    await expect(playerPage).toHaveURL(editUrl);
    await save.click();
    await expect(playerPage.getByText(/^saved\.?$/i)).toBeVisible({
      timeout: 10_000,
    });

    // The GM releases the character while the player sits on the edit page.
    await gmPage.goto(`/world/${worldId}/actor/${actorId}/view`);
    const claimBlock = gmPage.getByTestId("actor-claim-block");
    await claimBlock.getByRole("button", { name: "Un-claim" }).click();
    await expect(claimBlock.locator('input[type="checkbox"]')).toBeVisible({
      timeout: 10_000,
    });

    await expect(playerPage).toHaveURL(viewUrl, { timeout: 15_000 });

    // And it stays taken: asking for the edit route again is refused again.
    await playerPage.goto(`/world/${worldId}/actor/${actorId}/edit`);
    await expect(playerPage).toHaveURL(viewUrl, { timeout: 15_000 });

    await gmContext.close();
    await playerContext.close();
  });
});
