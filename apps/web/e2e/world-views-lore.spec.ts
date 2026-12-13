import type { Page } from "@playwright/test";
import { test, expect } from "./fixtures/test";
import {
  graphql,
  inviteAndJoinAsPlayer,
  registerAndCreateWorld,
  uniqueSuffix,
} from "./fixtures/helpers";

/**
 * Spec 105 (specs/105-world-shell-and-views), User Story 2: lore has a home
 * of its own. A tree as the Game Master filed it, a tag filter, search over
 * titles and text, what changed lately, a preview on the world's home, and
 * addresses that are the entry's id (FR-011). A hidden entry never reaches a
 * player: not as a row, a tag, a count, a hit or an excerpt.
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

async function entry(
  page: Page,
  worldId: string,
  title: string,
  content: string,
  options: { parentId?: string; tag?: string; hidden?: boolean } = {},
): Promise<string> {
  const { createLoreEntry } = await must<{ createLoreEntry: { id: string } }>(
    page,
    `mutation ($input: CreateLoreEntryInput!) { createLoreEntry(input: $input) { id } }`,
    { input: { worldId, title, content, hidden: options.hidden ?? false } },
  );
  const id = createLoreEntry.id;
  if (options.parentId) {
    await must(
      page,
      `mutation ($input: MoveLoreEntryInput!) { moveLoreEntry(input: $input) { id } }`,
      { input: { loreEntryId: id, parentId: options.parentId } },
    );
  }
  if (options.tag) {
    await must(
      page,
      `mutation ($input: LoreTagInput!) { addLoreTag(input: $input) }`,
      { input: { loreEntryId: id, tag: options.tag } },
    );
  }
  return id;
}

test.describe("world views: lore", () => {
  test("a wiki of its own, and a player sees only what they may", async ({
    page,
    browser,
  }) => {
    const suffix = uniqueSuffix();
    const worldId = await registerAndCreateWorld(
      page,
      `E2E Lore ${suffix}`,
      "e2elore",
    );
    const realm = await entry(page, worldId, "The Realm", "Where it all is.");
    const city = await entry(page, worldId, "Ravenhold", "A walled city.", {
      parentId: realm,
      tag: "places",
    });
    const tavern = await entry(
      page,
      worldId,
      "The Gilded Crow",
      "A tavern under Veldrath's shadow.",
      { parentId: city },
    );
    await entry(page, worldId, "The Red Hand", "A guild of thieves.", {
      tag: "faction",
    });
    const secret = await entry(
      page,
      worldId,
      "The Duke's Pact",
      "The duke serves the Veldrath cult.",
      { tag: "conspiracy", hidden: true },
    );

    const lorePage = `/world/${worldId}/lore`;

    // Scenario 6: the Game Master starts an entry from here; it opens at an
    // address that is its id (FR-011).
    await page.goto(lorePage);
    await page.getByTestId("new-lore-entry-title-input").fill("Old Roads");
    await page.getByTestId("add-lore-entry-button").click();
    await page.waitForURL(/\/lore\/[0-9a-f-]{36}\/edit$/);

    // Scenario 1: three deep, opened branch by branch; the address keeps it.
    await page.goto(lorePage);
    const tree = page.getByTestId("lore-destination-tree");
    await expect(tree.getByRole("link", { name: "The Realm" })).toBeVisible();
    await expect(tree.getByRole("link", { name: "Ravenhold" })).toHaveCount(0);
    await tree.getByRole("button", { name: "Open The Realm" }).click();
    await tree.getByRole("button", { name: "Open Ravenhold" }).click();
    await expect(
      tree.getByRole("link", { name: "The Gilded Crow" }),
    ).toBeVisible();
    expect(new URL(page.url()).searchParams.get("open")).toContain(realm);
    // The Game Master sees the hidden entry, marked.
    await expect(
      page.getByTestId(`lore-tree-node-${secret}`).getByText("Hidden"),
    ).toBeVisible();

    // An old title address still opens the entry, at its id.
    await page.goto(`/world/${worldId}/lore/the-gilded-crow/view`);
    await page.waitForURL(new RegExp(`/lore/${tavern}/view$`));

    // The player.
    const player = await inviteAndJoinAsPlayer(browser, page, worldId);
    await player.goto(lorePage);
    const playerTree = player.getByTestId("lore-destination-tree");
    await expect(
      playerTree.getByRole("link", { name: "The Realm" }),
    ).toBeVisible();

    // Scenario 2: a tag narrows the list, to the tag and the branch above it.
    await player
      .getByTestId("lore-tag-filter")
      .getByRole("button", { name: "#faction" })
      .click();
    await expect(
      playerTree.getByRole("link", { name: "The Red Hand" }),
    ).toBeVisible();
    await expect(
      playerTree.getByRole("link", { name: "Ravenhold" }),
    ).toHaveCount(0);

    // Scenario 4: the hidden entry's own tag is nowhere for the player, nor
    // is the entry in the list or among the recent ones.
    await expect(
      player.getByTestId("lore-tag-filter").getByText("#conspiracy"),
    ).toHaveCount(0);
    await player.goto(lorePage);
    await expect(player.getByTestId("lore-recent")).not.toContainText(
      "Duke's Pact",
    );
    await expect(player.getByTestId("lore-destination")).not.toContainText(
      "Duke's Pact",
    );

    // Scenario 3: a word in the text finds the entry; the hidden one, which
    // says the same word, is no hit and lends nothing to an excerpt.
    await player.getByTestId("lore-search-input").fill("veldrath");
    const results = player.getByTestId("lore-search-results");
    await expect(
      results.getByTestId(`lore-search-hit-${tavern}`),
    ).toBeVisible();
    await expect(results.getByRole("listitem")).toHaveCount(1);
    await expect(results).not.toContainText("cult");

    // The hidden entry's address reads as missing.
    await player.goto(`/world/${worldId}/lore/${secret}/view`);
    await expect(
      player.getByRole("heading", { name: "Lore entry not found" }),
    ).toBeVisible();

    // Scenario 5: the home's preview leads to the lore page.
    await player.goto(`/world/${worldId}/compendium?tab=lore`);
    const preview = player.getByTestId("lore-preview");
    await expect(preview).toBeVisible();
    await expect(preview).not.toContainText("Duke's Pact");
    await preview.getByTestId("lore-preview-all").click();
    await player.waitForURL((url) => url.pathname === lorePage);
    await expect(
      player.getByTestId("world-sidebar-nav").locator('[aria-current="page"]'),
    ).toHaveAttribute("data-testid", "world-nav-lore");
  });
});
