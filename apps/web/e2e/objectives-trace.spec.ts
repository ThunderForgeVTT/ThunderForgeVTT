import type { Page } from "@playwright/test";
import { test, expect } from "./fixtures/test";
import {
  graphql,
  registerAndCreateWorld,
  uniqueSuffix,
} from "./fixtures/helpers";

/**
 * Spec 106 (specs/106-objectives-and-rewards), User Story 6: where did
 * this come from. An item granted as a reward says so in the inventory,
 * leading to the objective; an item added by hand says who added it; the
 * item's own page lists who received it and how.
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

async function item(page: Page, worldId: string, name: string) {
  const { createItem } = await must<{ createItem: { id: string } }>(
    page,
    `mutation ($input: CreateItemInput!) { createItem(input: $input) { id } }`,
    { input: { worldId, name, description: null } },
  );
  return createItem.id;
}

test.describe("objectives: trace", () => {
  test("a rewarded ring names its objective; a rope added by hand names who added it", async ({
    page,
  }) => {
    test.setTimeout(180_000);
    const suffix = uniqueSuffix();
    const worldId = await registerAndCreateWorld(
      page,
      `E2E Objectives Trace ${suffix}`,
    );
    const { createActor } = await must<{ createActor: { id: string } }>(
      page,
      `mutation ($input: CreateActorInput!) { createActor(input: $input) { id } }`,
      { input: { worldId, label: "Wren", isNpc: false } },
    );
    const wren = createActor.id;
    const rope = await item(page, worldId, `Rope ${suffix}`);
    const ring = await item(page, worldId, `Ring of Warmth ${suffix}`);
    await must(
      page,
      `mutation ($input: AddItemToInventoryInput!) { addItemToInventory(input: $input) { id } }`,
      { input: { actorId: wren, itemId: rope, quantity: 1 } },
    );
    const { createObjective } = await must<{ createObjective: { id: string } }>(
      page,
      `mutation ($w: UUID!) { createObjective(worldId: $w, input: { title: "Clear the chapel" }) { id } }`,
      { w: worldId },
    );
    await must(
      page,
      `mutation ($input: GrantRewardInput!) { grantReward(input: $input) { id } }`,
      {
        input: {
          worldId,
          objectiveId: createObjective.id,
          kind: "ITEM",
          itemId: ring,
          amount: 1,
          actorIds: [wren],
        },
      },
    );
    const { actorInventory } = await must<{
      actorInventory: { id: string; itemId: string }[];
    }>(
      page,
      `query ($actorId: UUID!) { actorInventory(actorId: $actorId) { id itemId } }`,
      { actorId: wren },
    );
    const row = (itemId: string) =>
      page.getByTestId(
        `inventory-entry-${actorInventory.find((e) => e.itemId === itemId)!.id}`,
      );

    await test.step("the ring's row leads to the objective it was granted for", async () => {
      await page.goto(`/world/${worldId}/actor/${wren}/view`);
      await row(ring).getByTestId("inventory-where-from").click();
      const origin = row(ring).getByTestId("inventory-origin");
      await expect(origin).toContainText(
        "Reward for Clear the chapel, granted by",
        { timeout: 15_000 },
      );
      await origin.getByRole("link").click();
      await expect(page).toHaveURL(
        new RegExp(`/objectives/${createObjective.id}$`),
      );
    });

    await test.step("the rope's row says it was added", async () => {
      await page.goto(`/world/${worldId}/actor/${wren}/view`);
      await row(rope).getByTestId("inventory-where-from").click();
      await expect(row(rope).getByTestId("inventory-origin")).toContainText(
        "Added by",
        { timeout: 15_000 },
      );
    });

    await test.step("the ring's page lists who received it", async () => {
      await page.goto(`/world/${worldId}/item/${ring}/view`);
      await expect(page.getByTestId(`item-receipt-${wren}`)).toContainText(
        "Wren: 1 — Reward for Clear the chapel",
        { timeout: 15_000 },
      );
    });
  });
});
