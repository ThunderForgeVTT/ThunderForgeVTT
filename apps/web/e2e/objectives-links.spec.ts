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
 * Spec 106 (specs/106-objectives-and-rewards), User Story 7: objectives
 * join the web of links. Text links an objective; the objective's place
 * lists it among what links there. A player follows these only once the
 * objective is shown to them, and a deleted objective's link stays words,
 * marked as leading nowhere for whoever may edit the text.
 */

type Gql<T> = { data?: T; errors?: { message: string }[] };

async function must<T>(
  page: Page,
  query: string,
  variables: Record<string, unknown>,
): Promise<T> {
  const result = await graphql<Gql<T>>(page, query, variables);
  expect(result.errors, JSON.stringify(result.errors)).toBeUndefined();
  return result.data as T;
}

test.describe("objectives: links", () => {
  test("an objective is linked to, and listed where it is set, as far as each reader may see", async ({
    page,
    browser,
  }) => {
    test.setTimeout(240_000);
    const suffix = uniqueSuffix();
    const worldId = await registerAndCreateWorld(
      page,
      `E2E Objectives Links ${suffix}`,
    );
    const chapelTitle = `Chapel of Saint Vey ${suffix}`;
    const { createLoreEntry } = await must<{
      createLoreEntry: { id: string };
    }>(
      page,
      `mutation ($input: CreateLoreEntryInput!) { createLoreEntry(input: $input) { id } }`,
      {
        input: {
          worldId,
          title: chapelTitle,
          content: "Old stones.",
          hidden: false,
        },
      },
    );
    const chapelId = createLoreEntry.id;
    const title = `Clear the chapel ${suffix}`;
    const { createObjective } = await must<{ createObjective: { id: string } }>(
      page,
      `mutation ($w: UUID!, $input: ObjectiveInput!) { createObjective(worldId: $w, input: $input) { id } }`,
      {
        w: worldId,
        input: {
          title,
          body: `Ghouls haunt [[${chapelTitle}]].`,
          placeLoreEntryId: chapelId,
        },
      },
    );
    const objectiveId = createObjective.id;
    const { createItem } = await must<{ createItem: { id: string } }>(
      page,
      `mutation ($input: CreateItemInput!) { createItem(input: $input) { id } }`,
      {
        input: {
          worldId,
          name: `Holy water ${suffix}`,
          description: `Needed to [[${title}]].`,
        },
      },
    );
    const itemId = createItem.id;
    const href = `/world/${worldId}/objectives/${objectiveId}`;

    await test.step("the Game Master follows the link, and the place lists the objective", async () => {
      await page.goto(`/world/${worldId}/item/${itemId}/view`);
      const text = page.getByTestId("item-description-text");
      await expect(text.locator(`a[href="${href}"]`)).toBeVisible({
        timeout: 15_000,
      });
      await page.goto(`/world/${worldId}/lore/${chapelId}/view`);
      await expect(
        page
          .getByTestId("lore-linked-from")
          .getByTestId(`linked-from-${objectiveId}`),
      ).toBeVisible({ timeout: 15_000 });
    });

    const player = await inviteAndJoinAsPlayer(
      browser,
      page,
      worldId,
      "e2eobjk",
    );
    try {
      await seatPlayer(page, player, worldId, "Wren");

      await test.step("a player it is hidden from reads words, and the place does not list it", async () => {
        await player.goto(`/world/${worldId}/item/${itemId}/view`);
        const text = player.getByTestId("item-description-text");
        await expect(text).toContainText(title, { timeout: 15_000 });
        await expect(text.locator(`a[href="${href}"]`)).toHaveCount(0);
        await player.goto(`/world/${worldId}/lore/${chapelId}/view`);
        await expect(player.getByTestId("lore-linked-from")).toBeVisible({
          timeout: 15_000,
        });
        await expect(
          player.getByTestId(`linked-from-${objectiveId}`),
        ).toHaveCount(0);
        const { loreLinkTargets } = await must<{
          loreLinkTargets: { kind: string }[];
        }>(
          player,
          `query ($w: UUID!, $p: String!) { loreLinkTargets(worldId: $w, prefix: $p) { kind } }`,
          { w: worldId, p: "Clear the chapel" },
        );
        expect(loreLinkTargets.map((t) => t.kind)).not.toContain("OBJECTIVE");
      });

      await must(
        page,
        `mutation ($w: UUID!, $id: UUID!) { reveal(worldId: $w, target: OBJECTIVE, targetId: $id) { id } }`,
        { w: worldId, id: objectiveId },
      );

      await test.step("once shown, the player follows it and sees it listed", async () => {
        await player.goto(`/world/${worldId}/item/${itemId}/view`);
        await expect(
          player
            .getByTestId("item-description-text")
            .locator(`a[href="${href}"]`),
        ).toBeVisible({ timeout: 15_000 });
        await player.goto(`/world/${worldId}/lore/${chapelId}/view`);
        await expect(
          player.getByTestId(`linked-from-${objectiveId}`),
        ).toBeVisible({ timeout: 15_000 });
      });

      await must(page, `mutation ($id: UUID!) { deleteObjective(id: $id) }`, {
        id: objectiveId,
      });

      await test.step("a deleted objective's link stays words, marked for the Game Master", async () => {
        await page.goto(`/world/${worldId}/item/${itemId}/view`);
        const text = page.getByTestId("item-description-text");
        await expect(text.locator(".lore-link-missing")).toContainText(title, {
          timeout: 15_000,
        });
        await expect(text.locator(`a[href="${href}"]`)).toHaveCount(0);
      });
    } finally {
      await player.context().close();
    }
  });
});
