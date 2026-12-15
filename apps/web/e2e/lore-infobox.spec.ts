import { test, expect, type Page } from "./fixtures/test";
import {
  graphql,
  inviteAndJoinAsPlayer,
  registerAndCreateWorld,
} from "./fixtures/helpers";

/**
 * Spec 108 US3: an entry's kind and its facts at a glance, links in them,
 * the Game Master's own facts kept from players, a world's own kinds, and
 * the index by kind.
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
): Promise<string> {
  const made = await must<{ createLoreEntry: { id: string } }>(
    page,
    `mutation ($input: CreateLoreEntryInput!) { createLoreEntry(input: $input) { id } }`,
    { input: { worldId, title, content, hidden: false } },
  );
  return made.createLoreEntry.id;
}

test.describe("Spec 108 US3: infobox", () => {
  test("a kind's facts beside the text, the Game Master's kept back", async ({
    page,
    browser,
  }) => {
    const worldId = await registerAndCreateWorld(
      page,
      "Infobox World",
      "e2einfo",
    );
    await createEntry(page, worldId, "Mother Hesk", "Keeper of the tab.");
    const tavern = await createEntry(
      page,
      worldId,
      "The Cracked Cauldron",
      "A crooked tavern by the docks.",
    );

    await test.step("the Game Master gives the entry a kind and its facts", async () => {
      await page.goto(`/world/${worldId}/lore/${tavern}/edit`);
      const editor = page.getByTestId("lore-infobox-editor");
      await editor.getByTestId("lore-kind-select").selectOption("location");
      await editor.getByTestId("lore-field-type").fill("Tavern");
      await editor.getByTestId("lore-field-ruler").fill("[[Mother Hesk]]");
      await editor.getByTestId("lore-field-secrets").fill("A smugglers' den");
      await editor.getByTestId("lore-infobox-save").click();
      await expect(editor.getByRole("status")).toHaveText("Saved.");

      await page.goto(`/world/${worldId}/lore/${tavern}/view`);
      const box = page.getByTestId("lore-infobox");
      await expect(box.getByTestId("lore-infobox-type")).toContainText(
        "Tavern",
      );
      await expect(
        box
          .getByTestId("lore-infobox-ruler")
          .getByRole("link", { name: "Mother Hesk" }),
      ).toBeVisible();
      await expect(box.getByTestId("lore-infobox-secrets")).toContainText(
        "A smugglers' den",
      );
    });

    await test.step("a player sees the facts, not the Game Master's", async () => {
      const player = await inviteAndJoinAsPlayer(browser, page, worldId);
      await player.goto(`/world/${worldId}/lore/${tavern}/view`);
      const box = player.getByTestId("lore-infobox");
      await expect(box.getByTestId("lore-infobox-type")).toContainText(
        "Tavern",
      );
      await expect(box.getByTestId("lore-infobox-secrets")).toHaveCount(0);
      await expect(player.getByText("smugglers")).toHaveCount(0);
      await player.close();
    });

    await test.step("a world's own kind, and the index by kind", async () => {
      await page.goto(`/world/${worldId}/lore`);
      const kinds = page.getByTestId("lore-kinds-editor");
      await kinds.locator("summary").click();
      await kinds.getByTestId("lore-kind-name").fill("Ship");
      await kinds.getByRole("button", { name: "Add kind" }).click();
      const ship = kinds.getByTestId("lore-kind-Ship");
      await ship.getByTestId("lore-kind-field-label").fill("Captain");
      await ship.getByRole("button", { name: "Add field" }).click();
      await expect(ship.getByText("Captain")).toBeVisible();

      const index = page.getByTestId("lore-kind-index");
      await index.locator("summary").click();
      await expect(
        index.getByRole("button", { name: "Location" }),
      ).toBeVisible();
      await expect(
        index.getByRole("link", { name: "The Cracked Cauldron" }),
      ).toBeVisible();
      await index.getByTestId("lore-kind-filter-field").selectOption("type");
      await index.getByTestId("lore-kind-filter-value").fill("forge");
      await expect(
        index.getByRole("link", { name: "The Cracked Cauldron" }),
      ).toHaveCount(0);
    });
  });
});
