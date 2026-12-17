import { test, expect, type Page } from "./fixtures/test";
import {
  graphql,
  inviteAndJoinAsPlayer,
  registerAndCreateWorld,
} from "./fixtures/helpers";

/**
 * Spec 108 US2: lore works like a wiki. Contents from the headings, the
 * section an entry files under, red links that write the entry they ask
 * for, other names that lead to the same entry, previews on a link,
 * mentions made links, an A–Z index, and the Game Master's upkeep lists.
 */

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
  if (!result.data || result.errors?.length) {
    throw new Error(JSON.stringify(result.errors ?? result));
  }
  return result.data;
}

async function createEntry(
  page: Page,
  worldId: string,
  title: string,
  content: string,
  hidden = false,
): Promise<string> {
  const made = await must<{ createLoreEntry: { id: string } }>(
    page,
    `mutation ($input: CreateLoreEntryInput!) { createLoreEntry(input: $input) { id } }`,
    { input: { worldId, title, content, hidden } },
  );
  return made.createLoreEntry.id;
}

test.describe("Spec 108 US2: lore as a wiki", () => {
  test("contents, sections, red links, aliases, previews, mentions and indexes", async ({
    page,
    browser,
  }) => {
    const worldId = await registerAndCreateWorld(page, "Wiki World", "e2ewiki");
    // Spec 113 FR-001/FR-002 link names on save in a new world; this
    // scenario is spec 108's manual tools, so it writes with that off.
    await must(
      page,
      `mutation ($w: UUID!) { setLoreAutoLink(worldId: $w, on: false) }`,
      { w: worldId },
    );
    const hesk = await createEntry(
      page,
      worldId,
      "Mother Hesk",
      "Keeper of the Cracked Cauldron's tab, and of its grudges.",
    );
    const tavern = await createEntry(
      page,
      worldId,
      "The Cracked Cauldron",
      [
        "A crooked tavern. Ask [[Hesk]] about credit, or [[The Humming Order]].",
        "",
        "## The Taproom",
        "",
        "Mother Hesk pours.",
        "",
        "## The Cellar",
        "",
        "Nobody goes down there.",
      ].join("\n"),
    );
    const cellar = await createEntry(page, worldId, "Cellar Door", "Locked.");
    await must(
      page,
      `mutation ($input: MoveLoreEntryInput!) { moveLoreEntry(input: $input) { id } }`,
      { input: { loreEntryId: cellar, parentId: tavern } },
    );

    await test.step("an alias makes a link resolve", async () => {
      await page.goto(`/world/${worldId}/lore/${hesk}/edit`);
      const aliases = page.getByTestId("lore-aliases");
      await aliases.getByTestId("lore-alias-input").fill("Hesk");
      await aliases.getByRole("button", { name: "Add" }).click();
      await expect(aliases.getByText("Hesk", { exact: true })).toBeVisible();
      // A name another entry holds is refused, with the reason.
      await aliases
        .getByTestId("lore-alias-input")
        .fill("The Cracked Cauldron");
      await aliases.getByRole("button", { name: "Add" }).click();
      await expect(aliases.getByRole("alert")).toContainText("already");
    });

    await test.step("contents, the section, and a preview on a link", async () => {
      await page.goto(`/world/${worldId}/lore/${tavern}/view`);
      // Under 90rem the contents sit collapsed above the text.
      const contents = page.getByTestId("lore-contents");
      await contents.locator("summary").click();
      await expect(
        contents.getByRole("link", { name: "The Cellar" }).first(),
      ).toBeVisible();
      await expect(page.getByTestId("lore-children")).toContainText(
        "Cellar Door",
      );
      const text = page.getByTestId("lore-markdown-rendered");
      const link = text.locator(`a.lore-link[href*="${hesk}"]`);
      await expect(link).toHaveText("Hesk");
      await link.hover();
      await expect(page.getByTestId("lore-link-preview")).toContainText(
        "Keeper of the Cracked Cauldron",
      );
    });

    await test.step("a mention is made a link in one step", async () => {
      await page.goto(`/world/${worldId}/lore/${hesk}/view`);
      const mentions = page.getByTestId("lore-unlinked-mentions");
      await expect(mentions).toContainText("Mother Hesk pours.");
      await mentions.getByTestId("lore-link-mention").first().click();
      await expect(mentions).toHaveCount(0, { timeout: 15_000 });
    });

    await test.step("upkeep lists the wanted title, and a red link writes it", async () => {
      await page.goto(`/world/${worldId}/lore`);
      await expect(page.getByTestId("lore-wanted")).toContainText(
        "The Humming Order",
      );
      await page.goto(`/world/${worldId}/lore/${tavern}/view`);
      await page
        .getByTestId("lore-markdown-rendered")
        .locator("a.lore-link-missing", { hasText: "The Humming Order" })
        .click();
      await expect(page).toHaveURL(/\/lore\/[^/]+\/edit$/);
      await expect(
        page.getByRole("heading", { name: "The Humming Order" }),
      ).toBeVisible();
    });

    await test.step("the A–Z index and a random entry", async () => {
      await page.goto(`/world/${worldId}/lore`);
      const az = page.getByTestId("lore-a-z");
      await az.locator("summary").click();
      await expect(az.locator("#lore-letter-M")).toContainText("Mother Hesk");
      await expect(az.locator("#lore-letter-C")).toContainText(
        "The Cracked Cauldron",
      );
      await page.getByTestId("lore-random").click();
      await expect(page).toHaveURL(/\/lore\/[^/]+\/view$/);
    });

    await test.step("a player sees no red link, no upkeep and no hidden draft", async () => {
      const player = await inviteAndJoinAsPlayer(browser, page, worldId);
      await player.goto(`/world/${worldId}/lore/${tavern}/view`);
      const text = player.getByTestId("lore-markdown-rendered");
      await expect(text).toContainText("Hesk");
      // The new entry was written hidden: the player reads plain words.
      await expect(text.locator("a.lore-link-missing")).toHaveCount(0);
      await expect(text).toContainText("The Humming Order");
      await player.goto(`/world/${worldId}/lore`);
      await expect(player.getByTestId("lore-destination")).toBeVisible();
      await expect(player.getByTestId("lore-upkeep")).toHaveCount(0);
    });
  });
});
