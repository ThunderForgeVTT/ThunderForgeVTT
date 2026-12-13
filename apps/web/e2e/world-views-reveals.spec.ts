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
 * Spec 105 (specs/105-world-shell-and-views), User Story 4: a player's
 * world is about their character. The Game Master shows a hidden NPC to the
 * party and a hidden lore entry to one character; each player's home lists
 * what their character was shown, and a withdrawal takes it away again.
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

async function myCharacter(page: Page, worldId: string): Promise<string> {
  const { myCharacters } = await must<{ myCharacters: { id: string }[] }>(
    page,
    `query ($w: UUID!) { myCharacters(worldId: $w) { id } }`,
    { w: worldId },
  );
  expect(myCharacters.length).toBeGreaterThan(0);
  return myCharacters[0].id;
}

test.describe("world views: reveals", () => {
  test("what the Game Master shows reaches the right characters, and goes when withdrawn", async ({
    page,
    browser,
  }) => {
    test.setTimeout(240_000);
    const suffix = uniqueSuffix();
    const worldId = await registerAndCreateWorld(page, `E2E Reveals ${suffix}`);

    const wren = await inviteAndJoinAsPlayer(browser, page, worldId, "e2erevw");
    const bram = await inviteAndJoinAsPlayer(browser, page, worldId, "e2erevb");
    try {
      await seatPlayer(page, wren, worldId, "Wren");
      await seatPlayer(page, bram, worldId, "Bram");
      const wrenId = await myCharacter(wren, worldId);

      const { createActor } = await must<{ createActor: { id: string } }>(
        page,
        `mutation ($input: CreateActorInput!) { createActor(input: $input) { id } }`,
        { input: { worldId, label: `Masked Stranger ${suffix}`, isNpc: true } },
      );
      const npc = createActor.id;
      await must(
        page,
        `mutation ($id: UUID!) { setActorVisibleToPlayers(actorId: $id, visible: false) { id } }`,
        { id: npc },
      );
      const { createLoreEntry } = await must<{
        createLoreEntry: { id: string };
      }>(
        page,
        `mutation ($input: CreateLoreEntryInput!) { createLoreEntry(input: $input) { id } }`,
        {
          input: {
            worldId,
            title: `The Duke's Pact ${suffix}`,
            content: "Sworn in blood.",
            hidden: true,
          },
        },
      );
      const pact = createLoreEntry.id;

      await test.step("an NPC no one was shown appears nowhere for players", async () => {
        await bram.goto(`/world/${worldId}`);
        await expect(bram.getByTestId("player-met")).toContainText(
          "No one yet.",
          { timeout: 20_000 },
        );
        await bram.goto(`/world/${worldId}/actor/${npc}/view`);
        await expect(
          bram.getByRole("heading", { name: "Actor not found" }),
        ).toBeVisible({ timeout: 20_000 });
      });

      await test.step("the Game Master shows the party the NPC, in one click", async () => {
        await page.goto(`/world/${worldId}/actor/${npc}/view`);
        const control = page.getByTestId("reveal-control");
        await control.getByTestId("reveal-party").click();
        await expect(control.getByTestId("reveal-chip-party")).toBeVisible({
          timeout: 15_000,
        });
      });

      await test.step("and shows Wren alone the pact, as a secret", async () => {
        await page.goto(`/world/${worldId}/lore/${pact}/view`);
        await expect(page.getByTestId("lore-hidden-toggle")).toBeChecked({
          timeout: 15_000,
        });
        const control = page.getByTestId("reveal-control");
        await control.getByTestId("reveal-some").click();
        await control.getByTestId(`reveal-pick-${wrenId}`).check();
        await control.getByTestId("reveal-some-confirm").click();
        await expect(
          control.getByTestId(`reveal-chip-${wrenId}`),
        ).toContainText("Wren only", { timeout: 15_000 });
      });

      await test.step("Wren's home lists both, the pact as hers alone", async () => {
        await wren.goto(`/world/${worldId}`);
        await expect(wren.getByTestId(`player-met-${npc}`)).toBeVisible({
          timeout: 20_000,
        });
        const knows = wren.getByTestId("player-knows");
        await expect(knows.getByTestId(`player-knows-${pact}`)).toBeVisible();
        await expect(knows).toContainText("only you");
        await knows.getByTestId(`player-knows-${pact}`).click();
        await expect(wren.getByText("Sworn in blood.")).toBeVisible({
          timeout: 20_000,
        });
      });

      await test.step("Bram met the NPC but knows nothing of the pact", async () => {
        await bram.goto(`/world/${worldId}`);
        await expect(bram.getByTestId(`player-met-${npc}`)).toBeVisible({
          timeout: 20_000,
        });
        await expect(bram.getByTestId(`player-knows-${pact}`)).toHaveCount(0);
        await bram.goto(`/world/${worldId}/lore/${pact}/view`);
        await expect(
          bram.getByRole("heading", { name: "Lore entry not found" }),
        ).toBeVisible({ timeout: 20_000 });
      });

      await test.step("withdrawn, the NPC is gone from Bram's home and its page", async () => {
        await page.goto(`/world/${worldId}/actor/${npc}/view`);
        await page
          .getByTestId("reveal-control")
          .getByTestId("reveal-withdraw-party")
          .click();
        await expect(
          page.getByTestId("reveal-control").getByTestId("reveal-chip-party"),
        ).toHaveCount(0, { timeout: 15_000 });

        await bram.goto(`/world/${worldId}`);
        await expect(bram.getByTestId("player-met")).toContainText(
          "No one yet.",
          { timeout: 20_000 },
        );
        await bram.goto(`/world/${worldId}/actor/${npc}/view`);
        await expect(
          bram.getByRole("heading", { name: "Actor not found" }),
        ).toBeVisible({ timeout: 20_000 });
      });
    } finally {
      await wren.context().close();
      await bram.context().close();
    }
  });
});
