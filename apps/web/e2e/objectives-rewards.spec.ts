import type { Page } from "@playwright/test";
import { test, expect } from "./fixtures/test";
import {
  graphql,
  inviteAndJoinAsPlayer,
  registerAndCreateWorld,
  setWorldSystem,
  uniqueSuffix,
} from "./fixtures/helpers";

/**
 * Spec 106 (specs/106-objectives-and-rewards), User Story 4: the Game
 * Master plans rewards and grants them. The server puts coins on the
 * sheet and items in the inventory in the same step that records the
 * grant; a planned reward is granted once; taking a grant back takes what
 * is still there and names what is not. Currency is offered only where the
 * game system declares it.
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

async function character(page: Page, worldId: string, label: string) {
  const { createActor } = await must<{ createActor: { id: string } }>(
    page,
    `mutation ($input: CreateActorInput!) { createActor(input: $input) { id } }`,
    { input: { worldId, label, isNpc: false } },
  );
  return createActor.id;
}

/** A 5e character whose sheet is filled in: a sheet without hit points is
 * not a sheet the system accepts coins on. */
async function fiveEcharacter(page: Page, worldId: string, label: string) {
  const actorId = await character(page, worldId, label);
  await must(
    page,
    `mutation ($input: GraphQLUpdateActorSystemDataInput!) { updateActorSystemData(input: $input) { id } }`,
    {
      input: {
        actorId,
        gameSystemId: "dnd5e",
        dataType: "resource_data",
        data: { max_hp: 10, current_hp: 10 },
      },
    },
  );
  return actorId;
}

async function objectiveShownToParty(page: Page, worldId: string) {
  const { createObjective } = await must<{ createObjective: { id: string } }>(
    page,
    `mutation ($w: UUID!) { createObjective(worldId: $w, input: { title: "Clear the chapel" }) { id } }`,
    { w: worldId },
  );
  await must(
    page,
    `mutation ($w: UUID!, $id: UUID!) { reveal(worldId: $w, target: OBJECTIVE, targetId: $id) { id } }`,
    { w: worldId, id: createObjective.id },
  );
  return createObjective.id;
}

async function sheet(page: Page, actorId: string) {
  const { actorSystemData } = await must<{
    actorSystemData: {
      resourceData: Record<string, any> | null; // eslint-disable-line @typescript-eslint/no-explicit-any
      traitData: Record<string, any> | null; // eslint-disable-line @typescript-eslint/no-explicit-any
    } | null;
  }>(
    page,
    `query ($actorId: UUID!) { actorSystemData(actorId: $actorId) { resourceData traitData } }`,
    { actorId },
  );
  return actorSystemData;
}

const GRANT = `
  mutation ($input: GrantRewardInput!) {
    grantReward(input: $input) { id receipts { actorLabel amount } }
  }
`;

test.describe("objectives: rewards", () => {
  test("5e: gold split on the sheets, granted once, an item taken back names what is gone", async ({
    page,
    browser,
  }) => {
    test.setTimeout(240_000);
    const suffix = uniqueSuffix();
    const worldId = await registerAndCreateWorld(
      page,
      `E2E Objectives Rewards ${suffix}`,
    );
    await setWorldSystem(page, worldId, "dnd5e");
    const aria = await fiveEcharacter(page, worldId, "Aria");
    const bram = await fiveEcharacter(page, worldId, "Bram");
    const objective = await objectiveShownToParty(page, worldId);
    const player = await inviteAndJoinAsPlayer(
      browser,
      page,
      worldId,
      "e2eobjr",
    );
    try {
      await test.step("the system's coins and experience are offered", async () => {
        const { rewardUnits } = await must<{
          rewardUnits: { id: string; kind: string }[];
        }>(page, `query ($w: UUID!) { rewardUnits(worldId: $w) { id kind } }`, {
          w: worldId,
        });
        expect(rewardUnits.map((u) => u.id)).toEqual([
          "cp",
          "sp",
          "ep",
          "gp",
          "pp",
          "xp",
        ]);
      });

      await test.step("the Game Master plans 31 gold, and grants it shared with the split shown first", async () => {
        await page.goto(`/world/${worldId}/objectives/${objective}`);
        await page.getByTestId("planned-reward-kind").selectOption("CURRENCY");
        await page.getByTestId("planned-reward-unit").selectOption("gp");
        await page.getByTestId("planned-reward-amount").fill("31");
        await page.getByTestId("planned-reward-known").check();
        await page.getByTestId("planned-reward-add").click();
        const planned = page.locator('[data-testid^="planned-reward-grant-"]');
        await expect(planned).toHaveCount(1, { timeout: 15_000 });
        await planned.click();
        await expect(page.getByTestId(`grant-pick-${aria}`)).toBeChecked();
        await expect(page.getByTestId(`grant-pick-${bram}`)).toBeChecked();
        await page.getByTestId("grant-share-shared").check();
        await expect(page.getByTestId("grant-split")).toContainText("Aria: 16");
        await expect(page.getByTestId("grant-split")).toContainText("Bram: 15");
        await page.getByTestId("grant-confirm").click();
        await expect(page.getByTestId("reward-grants")).toContainText(
          "31 Gold pieces",
          { timeout: 15_000 },
        );
        expect((await sheet(page, aria))?.resourceData?.coins?.gp).toBe(16);
        expect((await sheet(page, bram))?.resourceData?.coins?.gp).toBe(15);
      });

      await test.step("a planned reward is granted once, and a player grants nothing", async () => {
        const { objective: read } = await must<{
          objective: { rewards: { id: string; granted: boolean }[] };
        }>(
          page,
          `query ($w: UUID!, $id: UUID!) { objective(worldId: $w, id: $id) { rewards { id granted } } }`,
          { w: worldId, id: objective },
        );
        expect(read.rewards[0].granted).toBe(true);
        const again = await graphql<Gql<unknown>>(page, GRANT, {
          input: {
            worldId,
            plannedRewardId: read.rewards[0].id,
            actorIds: [aria],
          },
        });
        expect(again.errors?.[0]?.message).toContain(
          "already granted, to Aria, Bram",
        );
        const refused = await graphql<Gql<unknown>>(player, GRANT, {
          input: {
            worldId,
            objectiveId: objective,
            kind: "TEXT",
            body: "A favour",
            actorIds: [aria],
          },
        });
        expect(refused.errors?.[0]?.message).toContain("Game Master");
      });

      await test.step("an item given away since: taking back names what could not be", async () => {
        const { createItem } = await must<{ createItem: { id: string } }>(
          page,
          `mutation ($input: CreateItemInput!) { createItem(input: $input) { id } }`,
          {
            input: {
              worldId,
              name: `Ring of Warmth ${suffix}`,
              description: null,
            },
          },
        );
        await must(page, GRANT, {
          input: {
            worldId,
            objectiveId: objective,
            kind: "ITEM",
            itemId: createItem.id,
            amount: 2,
            actorIds: [aria],
          },
        });
        const { actorInventory } = await must<{
          actorInventory: { id: string; itemId: string; quantity: number }[];
        }>(
          page,
          `query ($actorId: UUID!) { actorInventory(actorId: $actorId) { id itemId quantity } }`,
          { actorId: aria },
        );
        const ring = actorInventory.find((e) => e.itemId === createItem.id)!;
        expect(ring.quantity).toBe(2);
        await must(
          page,
          `mutation ($input: AdjustInventoryQuantityInput!) { adjustInventoryQuantity(input: $input) { id } }`,
          { input: { inventoryEntryId: ring.id, quantity: 1 } },
        );

        await page.reload();
        const revoke = page
          .locator('[data-testid^="reward-grant-revoke-"]')
          .first();
        await expect(page.getByTestId("reward-grants")).toContainText(
          "Ring of Warmth",
          { timeout: 15_000 },
        );
        await revoke.click();
        await expect(page.getByTestId("reward-notice")).toContainText(
          "Could not take back 1 of 2 from Aria",
          { timeout: 15_000 },
        );
      });
    } finally {
      await player.context().close();
    }
  });

  test("Roll for Shoes: XP is advancement, and there is no currency", async ({
    page,
  }) => {
    test.setTimeout(120_000);
    const worldId = await registerAndCreateWorld(
      page,
      `E2E Objectives Shoes ${uniqueSuffix()}`,
    );
    await setWorldSystem(page, worldId, "roll_for_shoes");
    const wren = await character(page, worldId, "Wren");
    const objective = await objectiveShownToParty(page, worldId);

    const { rewardUnits } = await must<{
      rewardUnits: { id: string; kind: string }[];
    }>(page, `query ($w: UUID!) { rewardUnits(worldId: $w) { id kind } }`, {
      w: worldId,
    });
    expect(rewardUnits).toEqual([{ id: "xp", kind: "ADVANCEMENT" }]);

    const before = Number((await sheet(page, wren))?.resourceData?.xp ?? 0);
    await must(page, GRANT, {
      input: {
        worldId,
        objectiveId: objective,
        kind: "ADVANCEMENT",
        unit: "xp",
        amount: 2,
        actorIds: [wren],
      },
    });
    expect((await sheet(page, wren))?.resourceData?.xp).toBe(before + 2);

    const coins = await graphql<Gql<unknown>>(page, GRANT, {
      input: {
        worldId,
        objectiveId: objective,
        kind: "CURRENCY",
        unit: "gp",
        amount: 5,
        actorIds: [wren],
      },
    });
    expect(coins.errors?.[0]?.message).toContain("declares no `gp`");

    await page.goto(`/world/${worldId}/objectives/${objective}`);
    await expect(
      page.getByTestId("planned-reward-kind").locator("option"),
    ).toHaveText(["An item", "Advancement", "A boon", "Written"]);
  });
});
