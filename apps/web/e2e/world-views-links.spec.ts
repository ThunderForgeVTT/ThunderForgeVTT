import type { Page } from "@playwright/test";
import { test, expect } from "./fixtures/test";
import {
  graphql,
  inviteAndJoinAsPlayer,
  registerAndCreateWorld,
  seatPlayer,
  uniqueSuffix,
} from "./fixtures/helpers";

/**
 * Spec 105 (specs/105-world-shell-and-views), User Story 5: links across
 * kinds. An item's description links lore; the lore page lists the item
 * among what links to it; a link opens inside the world's frame. A link to
 * what a reader may not see reads as plain words, and a player's link to
 * something hidden from them stays words for everyone (FR-023a).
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

async function lore(
  page: Page,
  worldId: string,
  title: string,
  hidden: boolean,
): Promise<string> {
  const { createLoreEntry } = await must<{ createLoreEntry: { id: string } }>(
    page,
    `mutation ($input: CreateLoreEntryInput!) { createLoreEntry(input: $input) { id } }`,
    { input: { worldId, title, content: "Old stones.", hidden } },
  );
  return createLoreEntry.id;
}

test.describe("world views: links", () => {
  test("links cross kinds, open in the frame, and keep to what each reader may see", async ({
    page,
    browser,
  }) => {
    test.setTimeout(240_000);
    const suffix = uniqueSuffix();
    const worldId = await registerAndCreateWorld(page, `E2E Links ${suffix}`);
    const town = `Ravenhold ${suffix}`;
    const pact = `The Duke's Pact ${suffix}`;
    const townId = await lore(page, worldId, town, false);
    const pactId = await lore(page, worldId, pact, true);

    const { createItem } = await must<{ createItem: { id: string } }>(
      page,
      `mutation ($input: CreateItemInput!) { createItem(input: $input) { id } }`,
      {
        input: {
          worldId,
          name: `Lantern ${suffix}`,
          description: `Lit in [[${town}]]. Bound by [[${pact}]].`,
        },
      },
    );
    const itemId = createItem.id;
    const townHref = `/world/${worldId}/lore/${townId}/view`;
    const pactHref = `/world/${worldId}/lore/${pactId}/view`;

    await test.step("the Game Master's item links both, and a link stays in the frame", async () => {
      await page.goto(`/world/${worldId}/item/${itemId}/view`);
      const text = page.getByTestId("item-description-text");
      await expect(text.locator(`a[href="${townHref}"]`)).toBeVisible({
        timeout: 15_000,
      });
      await expect(text.locator(`a[href="${pactHref}"]`)).toBeVisible();

      // Nothing reloads: a marker on the window survives the click.
      await page.evaluate(() => {
        (window as unknown as { __tfStay?: boolean }).__tfStay = true;
      });
      await text.locator(`a[href="${townHref}"]`).click();
      await expect(page).toHaveURL(new RegExp(`${townHref}$`));
      await expect(page.getByTestId("world-frame-home")).toBeVisible();
      expect(
        await page.evaluate(
          () => (window as unknown as { __tfStay?: boolean }).__tfStay,
        ),
      ).toBe(true);

      // The lore page lists the item among what links here.
      const linked = page.getByTestId("lore-linked-from");
      await expect(linked.getByTestId(`linked-from-${itemId}`)).toBeVisible({
        timeout: 15_000,
      });
    });

    const player = await inviteAndJoinAsPlayer(
      browser,
      page,
      worldId,
      "e2elnk",
    );
    try {
      await seatPlayer(page, player, worldId, "Wren");

      await test.step("a player reads the hidden entry's link as words", async () => {
        await player.goto(`/world/${worldId}/item/${itemId}/view`);
        const text = player.getByTestId("item-description-text");
        await expect(text.locator(`a[href="${townHref}"]`)).toBeVisible({
          timeout: 15_000,
        });
        await expect(text).toContainText(pact);
        await expect(text.locator(`a[href="${pactHref}"]`)).toHaveCount(0);
        await expect(text.locator(".lore-link-broken")).toHaveCount(0);
      });

      await test.step("a player's link to what is hidden from them stays words for the Game Master too", async () => {
        const { myCharacters } = await must<{
          myCharacters: { id: string }[];
        }>(player, `query ($w: UUID!) { myCharacters(worldId: $w) { id } }`, {
          w: worldId,
        });
        const wren = myCharacters[0].id;
        await must(
          player,
          `mutation ($input: UpdateActorInput!) { updateActor(input: $input) { id } }`,
          {
            input: {
              actorId: wren,
              description: `Seeks [[${pact}]] from [[${town}]].`,
            },
          },
        );
        await page.goto(`/world/${worldId}/actor/${wren}/view`);
        const text = page.getByTestId("actor-description-text");
        await expect(text.locator(`a[href="${townHref}"]`)).toBeVisible({
          timeout: 15_000,
        });
        await expect(text).toContainText(pact);
        await expect(text.locator(`a[href="${pactHref}"]`)).toHaveCount(0);
      });
    } finally {
      await player.context().close();
    }
  });
});
