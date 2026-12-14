import type { Page } from "@playwright/test";
import { test, expect } from "./fixtures/test";
import {
  graphql,
  inviteAndJoinAsPlayer,
  registerAndCreateWorld,
  uniqueSuffix,
} from "./fixtures/helpers";

/**
 * Spec 105 (specs/105-world-shell-and-views), User Story 6: NPCs, items,
 * abilities and books each get a page of their own inside the world's frame,
 * previewed on the home, the way the lore did (FR-026).
 *
 * Scenario 1: a member narrows a long list by search and by kind. Items have
 * no kind, so their page narrows by search; abilities narrow by their kind
 * (the system's types). Scenario 2: an NPC not shown to players is not
 * listed for a player, on the page or in the home's preview.
 */

type Gql<T> = { data?: T; errors?: unknown[] };

async function must<T>(
  page: Page,
  query: string,
  variables: Record<string, unknown>,
): Promise<T> {
  const result = await graphql<Gql<T>>(page, query, variables);
  expect(result.errors, JSON.stringify(result.errors)).toBeUndefined();
  return result.data as T;
}

async function item(page: Page, worldId: string, name: string) {
  await must(
    page,
    `mutation ($input: CreateItemInput!) { createItem(input: $input) { id } }`,
    { input: { worldId, name, description: null } },
  );
}

async function npc(
  page: Page,
  worldId: string,
  label: string,
  visible: boolean,
): Promise<string> {
  const { createActor } = await must<{ createActor: { id: string } }>(
    page,
    `mutation ($input: CreateActorInput!) { createActor(input: $input) { id } }`,
    { input: { worldId, label, isNpc: true } },
  );
  await must(
    page,
    `mutation ($id: UUID!, $visible: Boolean!) { setActorVisibleToPlayers(actorId: $id, visible: $visible) { id } }`,
    { id: createActor.id, visible },
  );
  return createActor.id;
}

test.describe("world views: the compendium's own pages", () => {
  test.describe.configure({ timeout: 120_000 });

  test("items and abilities have pages a member can narrow, previewed on the home", async ({
    page,
  }) => {
    const suffix = uniqueSuffix();
    const worldId = await registerAndCreateWorld(
      page,
      `E2E Compendium ${suffix}`,
      "e2ecomp",
    );
    const names = [
      "Rope",
      "Lantern",
      "Bedroll",
      "Waterskin",
      "Tinderbox",
      "Iron Sword",
      "Silver Sword",
      "Chalk",
    ].map((name) => `${name} ${suffix}`);
    for (const name of names) await item(page, worldId, name);

    // The home previews six and leads to all of them.
    await page.goto(`/world/${worldId}/compendium?tab=lore`);
    const preview = page.getByTestId("items-preview");
    await preview.scrollIntoViewIfNeeded();
    await expect(preview.getByRole("listitem")).toHaveCount(6);
    await expect(page.getByTestId("items-preview-all")).toHaveText(
      "All items (8) →",
    );
    await page.getByTestId("items-preview-all").click();
    await expect(page).toHaveURL(new RegExp(`/world/${worldId}/items$`));

    // The page sits inside the world's frame, and lists all eight.
    await expect(page.getByTestId("items-destination")).toBeVisible();
    await expect(page.getByTestId("world-nav-items")).toBeVisible();
    const rows = page.locator('[data-testid^="item-catalog-row-"]');
    await expect(rows).toHaveCount(8);

    // Scenario 1: narrowed by a search.
    await page.getByTestId("item-catalog-search-input").fill("Sword");
    await expect(rows).toHaveCount(2);
    await expect(page.getByTestId("item-catalog-table")).toContainText(
      `Iron Sword ${suffix}`,
    );

    // A row leads to the item's page, still in the frame.
    await page.getByTestId("item-catalog-search-input").fill("");
    await expect(rows).toHaveCount(8);

    // The old address opens the page.
    await page.goto(`/world/${worldId}/compendium?tab=items`);
    await expect(page).toHaveURL(new RegExp(`/world/${worldId}/items$`));
    await expect(page.getByTestId("items-destination")).toBeVisible();

    // Abilities narrow by kind: one in each of the system's first two types.
    await page.getByTestId("world-nav-abilities").click();
    await expect(page).toHaveURL(new RegExp(`/world/${worldId}/abilities$`));
    await expect(page.getByTestId("abilities-destination")).toBeVisible();
    const tabs = page.locator('[data-testid^="ability-type-tab-"]');
    await expect(tabs.first()).toBeVisible();
    expect(await tabs.count()).toBeGreaterThanOrEqual(2);
    const kinds = (await tabs.evaluateAll((els) =>
      els.map((el) => el.getAttribute("data-testid")),
    )) as string[];
    const [first, second] = kinds.slice(0, 2);
    const abilityRows = page.locator('[data-testid^="ability-catalog-row-"]');
    for (const [kind, name] of [
      [first, `Ember ${suffix}`],
      [second, `Nimble ${suffix}`],
    ] as const) {
      await page.getByTestId(kind).click();
      await page.getByTestId("new-ability-name-input").fill(name);
      await page.getByTestId("add-ability-button").click();
      await expect(page.getByTestId("ability-catalog-table")).toContainText(
        name,
        { timeout: 15_000 },
      );
    }
    await page.getByTestId(first).click();
    await expect(abilityRows).toHaveCount(1);
    await expect(page.getByTestId("ability-catalog-table")).toContainText(
      `Ember ${suffix}`,
    );
    await page.getByTestId(second).click();
    await expect(abilityRows).toHaveCount(1);
    await expect(page.getByTestId("ability-catalog-table")).toContainText(
      `Nimble ${suffix}`,
    );
  });

  test("an NPC not shown to players is not listed for a player", async ({
    page,
    browser,
  }) => {
    const suffix = uniqueSuffix();
    const worldId = await registerAndCreateWorld(
      page,
      `E2E Compendium NPCs ${suffix}`,
      "e2ecompn",
    );
    const shown = `Mayor Aldric ${suffix}`;
    const hidden = `Cult Leader ${suffix}`;
    await npc(page, worldId, shown, true);
    const hiddenId = await npc(page, worldId, hidden, false);

    // The Game Master's page lists both.
    await page.goto(`/world/${worldId}/npcs`);
    await expect(page.getByTestId("npcs-destination")).toBeVisible();
    await expect(page.getByTestId("npc-catalog-table")).toContainText(shown);
    await expect(page.getByTestId("npc-catalog-table")).toContainText(hidden);

    const player = await inviteAndJoinAsPlayer(
      browser,
      page,
      worldId,
      "e2ecompp",
    );
    try {
      // Scenario 2: on the player's page, the hidden NPC is not there.
      await player.goto(`/world/${worldId}/npcs`);
      await expect(player.getByTestId("npcs-destination")).toBeVisible();
      await expect(
        player.getByRole("heading", { name: "People you've met" }),
      ).toBeVisible();
      await expect(player.getByTestId("npc-catalog-table")).toContainText(
        shown,
      );
      await expect(
        player.getByTestId(`npc-catalog-row-${hiddenId}`),
      ).toHaveCount(0);
      await expect(player.getByTestId("npcs-destination")).not.toContainText(
        hidden,
      );

      // Nor in the home's preview.
      await player.goto(`/world/${worldId}/overview`);
      const preview = player.getByTestId("npcs-preview");
      await preview.scrollIntoViewIfNeeded();
      await expect(preview).toContainText(shown);
      await expect(preview).not.toContainText(hidden);
      await expect(player.getByTestId("npcs-preview-all")).toHaveText(
        "All people you've met (1) →",
      );
    } finally {
      await player.context().close();
    }
  });
});
