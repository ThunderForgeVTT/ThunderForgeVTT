import { test, expect, type Page } from "./fixtures/test";
import {
  PRESET_HEROES,
  renderToken,
} from "../../../packages/heroes/src/index.ts";
import { chooseActorAction } from "./fixtures/content";
import { expectNoSidewaysScroll } from "./fixtures/layout";

/**
 * specs/011-world-compendium (Foundational + US1/US2 read paths): the
 * dedicated `/world/:id/compendium` route — a tabbed shell (NPCs real,
 * Items/Abilities placeholder) with a searchable NPC table and a
 * row-select preview panel docked to its right.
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
}

async function registerAndCreateWorld(
  page: Page,
  worldName: string,
): Promise<string> {
  await register(page, freshCredentials("e2ecompendium"));
  await page.waitForURL(/\/worlds\/create$/, { timeout: 15_000 });
  await page.locator("#world-name").fill(worldName);
  await page.getByRole("button", { name: /create world/i }).click();
  await page.waitForURL(/\/world\/[^/]+$/, { timeout: 15_000 });
  const match = /\/world\/([^/]+)$/.exec(new URL(page.url()).pathname);
  if (!match) {
    throw new Error(`Could not extract world id from URL: ${page.url()}`);
  }
  return match[1];
}

/**
 * Seeds an NPC through the compendium's own authoring route (US1, T010).
 *
 * Kept local rather than moved to `fixtures/content.ts`: this spec is *about*
 * the compendium, so it should break when the compendium's own flow changes.
 * The fixture exists for specs that merely need an actor to exist.
 */
async function addNpcFromStaging(
  page: Page,
  worldId: string,
  name: string,
): Promise<string> {
  await page.goto(`/world/${worldId}/compendium/npc/new`);
  await page.getByTestId("npc-editor-name-input").fill(name);
  await page.getByTestId("npc-editor-save").click();
  await page.waitForURL(/\/compendium\/npc\/[^/]+\/edit$/, { timeout: 15_000 });
  const actorId = /\/compendium\/npc\/([^/]+)\/edit$/.exec(page.url())![1];
  await page.goto(`/world/${worldId}/actors`);
  // Scoped: the world's page also names NPCs in the Players section.
  await expect(
    page.getByTestId("actors-gallery").getByRole("link", { name }),
  ).toBeVisible({ timeout: 10_000 });
  return actorId;
}

/**
 * Shows an NPC to the world's players from its own page. An NPC is hidden
 * from players until its Game Master does this (owner decision 2026-09-15).
 */
async function showNpcToPlayers(
  page: Page,
  worldId: string,
  actorId: string,
): Promise<void> {
  await page.goto(`/world/${worldId}/actor/${actorId}/view`);
  const toggle = page.getByTestId("actor-visible-toggle");
  await expect(toggle).not.toBeChecked({ timeout: 15_000 });
  // Not `check()`: the box follows the server's answer, so it is checked
  // only once the change has been saved, after `check()` has looked.
  await toggle.click();
  await expect(toggle).toBeChecked({ timeout: 10_000 });
}

test.describe("Compendium shell: tabs, NPC browse/search, row-select preview", () => {
  test("no tab of the compendium scrolls the page sideways at 375px", async ({
    page,
  }) => {
    // The actor art agent measured 292px of sideways scroll here at 375px.
    // Most of it was the world rail sitting beside the column; the last 44px
    // was the section tab strip, which grew to fit five labels. Both now stay
    // inside the viewport, and the strip scrolls on its own.
    const worldId = await registerAndCreateWorld(
      page,
      `E2E Compendium Phone ${uniqueSuffix()}`,
    );
    await page.setViewportSize({ width: 375, height: 812 });
    // Spec 105: each kind has its own page now.
    for (const tab of ["actors", "lore", "items", "abilities"]) {
      await page.goto(`/world/${worldId}/${tab}`);
      await expect(page.getByTestId(`${tab}-destination`)).toBeVisible({
        timeout: 15_000,
      });
      await expectNoSidewaysScroll(page, `${tab} page`);
    }
  });

  test("loads inside app chrome with Actors selected, real data, search, and preview", async ({
    page,
  }) => {
    const worldId = await registerAndCreateWorld(
      page,
      `E2E Compendium ${uniqueSuffix()}`,
    );
    const npcName = `Bo Jangles ${uniqueSuffix()}`;
    const npcId = await addNpcFromStaging(page, worldId, npcName);

    await page.goto(`/world/${worldId}/actors`);
    await expect(page.getByTestId("world-compendium-page")).toBeVisible({
      timeout: 15_000,
    });
    // App chrome (header nav), not the full-screen canvas.
    await expect(page.getByRole("link", { name: "Welcome" })).toBeVisible();
    await expect(page.locator("canvas")).toHaveCount(0);

    // Actors is where the compendium opens, with real data visible.
    await expect(page.getByTestId("world-nav-actors")).toHaveAttribute(
      "aria-current",
      "page",
    );
    await expect(page.getByTestId("actors-gallery")).toContainText(npcName);

    // Search narrows results instantly.
    await page.getByTestId("actors-search").fill("zzz-no-match-zzz");
    await expect(page.getByTestId("actors-no-match")).toBeVisible();
    await page.getByTestId("actors-search").fill("");
    await expect(page.getByTestId("actors-gallery")).toContainText(npcName);

    // The card's menu previews the actor without leaving the page.
    await chooseActorAction(page, npcId, "preview");
    await expect(page.getByTestId("actor-preview-panel")).toBeVisible();
    await expect(page.getByTestId("actor-preview-panel")).toContainText(
      npcName,
    );
    await expect(page.getByTestId("actor-preview-panel")).toContainText(
      "Non-Player Character",
    );

    await page.keyboard.press("Escape");
    await expect(page.getByTestId("actor-preview-panel")).toBeHidden();

    // Items tab (spec 013): fully real now — empty state, not "coming soon".
    await page.getByTestId("world-nav-items").click();
    await expect(page.getByText("No Items yet.")).toBeVisible();

    // Abilities was a placeholder when this test was written. Spec 025 built
    // it, and `abilities-compendium.spec.ts` now covers it properly — so the
    // assertion that used to live here ("Abilities — coming soon") described
    // something the product deliberately no longer has. What is worth keeping
    // is the same claim the Items tab makes: a real empty state rather than a
    // placeholder, a blank table, or invented rows.
    // Spec 033 broke the flat list into a tab per ability type, named in the
    // system's own words (FR-002, FR-003). This world runs no system, so the
    // words are the application's — but the shape is a tab set with an empty
    // state inside it, not a single "No Abilities yet." line.
    await page.getByTestId("world-nav-abilities").click();
    await expect(page.getByTestId("ability-type-tabs")).toBeVisible();
    await expect(page.getByTestId("ability-tab-empty")).toBeVisible();
    await expect(page.getByTestId("compendium-coming-soon")).toHaveCount(0);
  });

  test("a non-member of the world cannot see its NPC data via the Compendium", async ({
    page,
    browser,
  }) => {
    const worldId = await registerAndCreateWorld(
      page,
      `E2E Compendium Private ${uniqueSuffix()}`,
    );
    await addNpcFromStaging(page, worldId, `Secret NPC ${uniqueSuffix()}`);

    const outsiderContext = await browser.newContext();
    const outsiderPage = await outsiderContext.newPage();
    try {
      await register(outsiderPage, freshCredentials("e2ecompendiumout"));
      await outsiderPage.waitForURL(/\/worlds\/create$/, { timeout: 15_000 });

      await outsiderPage.goto(`/world/${worldId}/actors`);
      // The compendium is a section of the world's page, and the world
      // itself refuses a non-member: the page says it could not be opened
      // and draws no section, so no NPC data at all.
      await expect(
        outsiderPage.getByRole("heading", {
          name: "This world could not be opened.",
        }),
      ).toBeVisible({ timeout: 10_000 });
      await expect(outsiderPage.getByTestId("actors-gallery")).toHaveCount(0);
    } finally {
      await outsiderContext.close();
    }
  });
});

/** Registers a brand-new account, creates a world it isn't the DM of by
 * joining someone else's invite — used for US2's Player-parity test. */
async function joinWorldAsPlayer(
  page: Page,
  worldId: string,
  inviteUrl: string,
  prefix: string,
): Promise<void> {
  await register(page, freshCredentials(prefix));
  await page.waitForURL(/\/worlds\/create$/, { timeout: 15_000 });
  await page.goto(inviteUrl);
  await page.getByRole("button", { name: "Join Campaign" }).click();
  await page.waitForURL(new RegExp(`/world/${worldId}(/actor-select)?$`), {
    timeout: 15_000,
  });
}

test.describe("US1: DM adds and edits an NPC from the Compendium", () => {
  test("DM adds an NPC via the Compendium, edits its description, and sees the update", async ({
    page,
  }) => {
    const worldId = await registerAndCreateWorld(
      page,
      `E2E Compendium DM ${uniqueSuffix()}`,
    );
    const npcName = `Compendium-Added NPC ${uniqueSuffix()}`;

    await page.goto(`/world/${worldId}/actors`);
    await expect(page.getByTestId("world-compendium-page")).toBeVisible({
      timeout: 15_000,
    });

    // The DM's route to a new NPC is a link to an editor page. Spec 031
    // FR-035 took the form off the list: authoring an NPC in a cramped block
    // inside the catalogue it was about to appear in was the complaint.
    await page.getByTestId("new-actor").click();
    await page.getByTestId("new-npc-link").click();
    await page.waitForURL(/\/compendium\/npc\/new$/, { timeout: 15_000 });
    await page.getByTestId("npc-editor-name-input").fill(npcName);
    await page
      .getByTestId("npc-editor-description-input")
      .fill("Original description");
    await page.getByTestId("npc-editor-save").click();
    await page.waitForURL(/\/compendium\/npc\/[^/]+\/edit$/, {
      timeout: 15_000,
    });
    const npcId = /\/npc\/([^/]+)\/edit$/.exec(page.url())![1];
    await page.goto(`/world/${worldId}/actors`);
    await expect(page.getByTestId("actors-gallery")).toContainText(npcName, {
      timeout: 10_000,
    });

    // Preview it, follow Edit from the preview, change its description.
    await chooseActorAction(page, npcId, "preview");
    await expect(page.getByTestId("actor-preview-panel")).toContainText(
      "Original description",
    );
    await page.getByTestId("actor-preview-panel-edit").click();
    await page.waitForURL(/\/actor\/[^/]+\/edit$/, { timeout: 15_000 });
    // The address changes at once, but the world's page stays on screen
    // until the editor's code arrives, and it has a Description field of its
    // own (the compendium's introduction, in System settings).
    const editor = page.getByTestId("actor-view");
    await expect(editor).toBeVisible({ timeout: 15_000 });
    const descriptionField = editor.getByLabel("Description");
    await descriptionField.fill("Updated via Compendium edit flow");
    await page.getByRole("button", { name: "Save" }).click();
    await expect(page.getByText("Saved.")).toBeVisible({ timeout: 10_000 });

    // Back on the Compendium, the update is visible in the preview.
    await page.goto(`/world/${worldId}/actors`);
    await chooseActorAction(page, npcId, "preview");
    await expect(page.getByTestId("actor-preview-panel")).toContainText(
      "Updated via Compendium edit flow",
    );
  });
});

test.describe("Hero art (playtest 2026-09-10 P8)", () => {
  test("a hero drawn as SVG uploads as a token, and is stored and served as WebP", async ({
    page,
  }) => {
    // Heroes are drawn as SVG because art composed from parts is easy to
    // make and change; the engine draws only raster images. So the server
    // draws an uploaded SVG to pixels and stores WebP, like any other upload.
    const worldId = await registerAndCreateWorld(
      page,
      `E2E Hero Art ${uniqueSuffix()}`,
    );
    await page.goto(`/world/${worldId}/compendium/npc/new`);
    await page.getByTestId("npc-editor-name-input").fill("Grom");
    await page.getByTestId("npc-editor-save").click();
    await page.waitForURL(/\/compendium\/npc\/[^/]+\/edit$/, {
      timeout: 15_000,
    });

    const grom = PRESET_HEROES.find((preset) => preset.slug === "grom")!;
    await page.getByTestId("actor-imagery-input-token").setInputFiles({
      name: "grom-token.svg",
      mimeType: "image/svg+xml",
      buffer: Buffer.from(renderToken(grom.spec)),
    });

    const preview = page.getByTestId("actor-imagery-preview-token");
    await expect(preview).toBeVisible({ timeout: 15_000 });
    // It drew: a browser handed bytes it cannot decode reports no width.
    await expect
      .poll(
        () =>
          preview.evaluate((img: HTMLImageElement) =>
            img.complete ? img.naturalWidth : 0,
          ),
        { timeout: 10_000 },
      )
      .toBeGreaterThan(0);

    // And what was stored is WebP, whatever was uploaded.
    const src = await preview.getAttribute("src");
    const response = await page.request.get(src!);
    expect(response.status()).toBe(200);
    expect(response.headers()["content-type"]).toBe("image/webp");
    const bytes = await response.body();
    expect(bytes.subarray(0, 4).toString("ascii")).toBe("RIFF");
    expect(bytes.subarray(8, 12).toString("ascii")).toBe("WEBP");
  });
});

test.describe("US2: a Player browses the Compendium with the same read access, minus DM controls", () => {
  test("Player sees identical browse/search/preview, no Add NPC, and no Edit on a Viewer-only NPC", async ({
    page,
    browser,
  }) => {
    const worldName = `E2E Compendium Player ${uniqueSuffix()}`;
    const worldId = await registerAndCreateWorld(page, worldName);
    const npcName = `Player-Visible NPC ${uniqueSuffix()}`;
    const npcId = await addNpcFromStaging(page, worldId, npcName);
    await showNpcToPlayers(page, worldId, npcId);
    // And one left hidden, which the player's catalogue must not list.
    const hiddenName = `Still-Hidden NPC ${uniqueSuffix()}`;
    await addNpcFromStaging(page, worldId, hiddenName);

    // Generate an invite from the world dashboard, mirroring the pattern
    // established in invite-membership.spec.ts / gm-staging-page.spec.ts.
    // Clipboard permission avoids invite-membership.spec.ts's documented
    // flakiness around the copy-to-clipboard side effect of this click.
    await page
      .context()
      .grantPermissions(["clipboard-read", "clipboard-write"]);
    await page.goto(`/world/${worldId}/players`);
    await page.getByRole("button", { name: "Generate Join Link" }).click();
    const inviteInput = page.locator("input[readonly]");
    await expect(inviteInput).toBeVisible({ timeout: 10_000 });
    const inviteUrl = await inviteInput.inputValue();
    const inviteUrlObj = new URL(inviteUrl);
    const inviteRelativePath = inviteUrlObj.pathname;

    const playerContext = await browser.newContext();
    const playerPage = await playerContext.newPage();
    try {
      await joinWorldAsPlayer(
        playerPage,
        worldId,
        inviteRelativePath,
        "e2ecompendiumplyr",
      );

      await playerPage.goto(`/world/${worldId}/actors`);
      await expect(playerPage.getByTestId("world-compendium-page")).toBeVisible(
        {
          timeout: 15_000,
        },
      );

      // Same browse/search/preview as the DM.
      await expect(playerPage.getByTestId("actors-gallery")).toContainText(
        npcName,
      );
      await expect(playerPage.getByTestId("actors-gallery")).not.toContainText(
        hiddenName,
      );
      await playerPage.getByTestId("actors-search").fill(npcName.slice(0, 6));
      await expect(playerPage.getByTestId("actors-gallery")).toContainText(
        npcName,
      );
      await playerPage
        .getByTestId("actors-gallery")
        .getByRole("button", { name: new RegExp(npcName) })
        .click();
      await playerPage.getByTestId("actor-action-preview").click();
      await expect(playerPage.getByTestId("actor-preview-panel")).toContainText(
        npcName,
      );

      // No route to authoring for a non-DM: the control is not there.
      await expect(playerPage.getByTestId("new-actor")).toHaveCount(0);

      // Default-Viewer access on this NPC (DM never granted the Player
      // Editor/Owner) — no Edit action in the preview panel, and the
      // inline row Edit link is also absent (both gated on the same
      // myPermissionLevel field, spec 010).
      await expect(
        playerPage.getByTestId("actor-preview-panel-view"),
      ).toBeVisible();
      await expect(
        playerPage.getByTestId("actor-preview-panel-edit"),
      ).toHaveCount(0);
    } finally {
      await playerContext.close();
    }
  });
});

/** Seeds an Item via the Compendium's own "Add Item" control (spec 013 US1). */
async function addItemFromCompendium(
  page: Page,
  worldId: string,
  name: string,
): Promise<void> {
  await page.goto(`/world/${worldId}/compendium/item/new`);
  await page.getByTestId("item-editor-name-input").fill(name);
  await page.getByTestId("item-editor-save").click();
  // Saving returns to the items tab, where the new item is listed.
  await page.waitForURL(/\/items$/, { timeout: 15_000 });
  await expect(
    page.getByTestId("item-catalog-table").getByText(name),
  ).toBeVisible({ timeout: 10_000 });
}

test.describe("Spec 013 US1: DM authors an Item with a description and structured effects", () => {
  test("DM adds an Item via the Compendium, adds effects, and sees them persist", async ({
    page,
  }) => {
    const worldId = await registerAndCreateWorld(
      page,
      `E2E Items DM ${uniqueSuffix()}`,
    );
    const itemName = `Potion of Healing ${uniqueSuffix()}`;

    await addItemFromCompendium(page, worldId, itemName);
    await expect(page.getByTestId("item-catalog-table")).toContainText(
      itemName,
      { timeout: 10_000 },
    );

    // Select it, follow Edit from the preview panel, add a heal effect.
    await page.getByTestId("item-catalog-table").getByText(itemName).click();
    await page.getByTestId("item-preview-panel-edit").click();
    await page.waitForURL(/\/item\/[^/]+\/edit$/, { timeout: 15_000 });

    await page.getByTestId("new-item-effect-formula").fill("3d6");
    await page.getByTestId("new-item-effect-target").fill("Hit Points");
    await page.getByTestId("add-item-effect-button").click();
    // Formula/target render as editable <input> values, not static text —
    // assert on the saved row's input values, not toContainText.
    const savedFormulaInput = page.locator(
      '[data-testid^="item-effect-row-"] input[aria-label="Effect formula"]',
    );
    await expect(savedFormulaInput).toHaveValue("3d6", { timeout: 10_000 });
    await expect(
      page.locator(
        '[data-testid^="item-effect-row-"] input[aria-label="Effect target"]',
      ),
    ).toHaveValue("Hit Points");

    // Reload confirms the effect persisted, matching the structured shape authored.
    await page.reload();
    await expect(savedFormulaInput).toHaveValue("3d6");
    await expect(
      page.locator(
        '[data-testid^="item-effect-row-"] input[aria-label="Effect target"]',
      ),
    ).toHaveValue("Hit Points");
  });

  test("rejects an empty effect formula without persisting it", async ({
    page,
  }) => {
    const worldId = await registerAndCreateWorld(
      page,
      `E2E Items Validation ${uniqueSuffix()}`,
    );
    const itemName = `Longsword ${uniqueSuffix()}`;
    await addItemFromCompendium(page, worldId, itemName);

    await page.getByTestId("item-catalog-table").getByText(itemName).click();
    await page.getByTestId("item-preview-panel-edit").click();
    await page.waitForURL(/\/item\/[^/]+\/edit$/, { timeout: 15_000 });

    // The "Add effect" control is disabled until both fields are filled,
    // so a whitespace-only formula never reaches the server (FR-006).
    await page.getByTestId("new-item-effect-target").fill("Hit Points");
    await expect(page.getByTestId("add-item-effect-button")).toBeDisabled();
  });

  test("refuses a formula longer than rolling allows and says why", async ({
    page,
  }) => {
    const worldId = await registerAndCreateWorld(
      page,
      `E2E Items Formula Length ${uniqueSuffix()}`,
    );
    const itemName = `Greatsword ${uniqueSuffix()}`;
    await addItemFromCompendium(page, worldId, itemName);

    await page.getByTestId("item-catalog-table").getByText(itemName).click();
    await page.getByTestId("item-preview-panel-edit").click();
    await page.waitForURL(/\/item\/[^/]+\/edit$/, { timeout: 15_000 });

    // 1 001 characters: one past the dice bound, refused on save.
    await page
      .getByTestId("new-item-effect-formula")
      .fill(`1d20${"+1".repeat(498)}1`);
    await page.getByTestId("new-item-effect-target").fill("Hit Points");
    await page.getByTestId("add-item-effect-button").click();
    await expect(
      page
        .getByTestId("item-effect-editor")
        .getByText("formula is longer than 1000 characters"),
    ).toBeVisible({ timeout: 10_000 });
    await expect(page.locator('[data-testid^="item-effect-row-"]')).toHaveCount(
      0,
    );
  });
});

test.describe("Spec 013 US4: a Player browses the Items tab with the same read access, minus DM controls", () => {
  test("Player sees identical browse/preview, no Add Item, and no Edit on a Viewer-only Item", async ({
    page,
    browser,
  }) => {
    const worldName = `E2E Items Player ${uniqueSuffix()}`;
    const worldId = await registerAndCreateWorld(page, worldName);
    const itemName = `Player-Visible Item ${uniqueSuffix()}`;
    await addItemFromCompendium(page, worldId, itemName);

    await page
      .context()
      .grantPermissions(["clipboard-read", "clipboard-write"]);
    await page.goto(`/world/${worldId}/players`);
    await page.getByRole("button", { name: "Generate Join Link" }).click();
    const inviteInput = page.locator("input[readonly]");
    await expect(inviteInput).toBeVisible({ timeout: 10_000 });
    const inviteUrl = await inviteInput.inputValue();
    const inviteRelativePath = new URL(inviteUrl).pathname;

    const playerContext = await browser.newContext();
    const playerPage = await playerContext.newPage();
    try {
      await joinWorldAsPlayer(
        playerPage,
        worldId,
        inviteRelativePath,
        "e2eitemsplyr",
      );

      await playerPage.goto(`/world/${worldId}/actors`);
      await playerPage.getByTestId("world-nav-items").click();

      // Same browse/preview as the DM.
      await expect(playerPage.getByTestId("item-catalog-table")).toContainText(
        itemName,
      );
      await playerPage
        .getByTestId("item-catalog-table")
        .getByText(itemName)
        .click();
      await expect(playerPage.getByTestId("item-preview-panel")).toContainText(
        itemName,
      );

      // No route to authoring for a non-DM (FR-002/FR-008).
      await expect(playerPage.getByTestId("new-item-link")).toHaveCount(0);

      // Default-Viewer access on this Item — no Edit action anywhere.
      await expect(
        playerPage.getByTestId("item-preview-panel-view"),
      ).toBeVisible();
      await expect(
        playerPage.getByTestId("item-preview-panel-edit"),
      ).toHaveCount(0);
      await expect(
        playerPage.locator('[data-testid^="item-catalog-edit-"]'),
      ).toHaveCount(0);
    } finally {
      await playerContext.close();
    }
  });
});
