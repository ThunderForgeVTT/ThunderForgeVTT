/**
 * Spec 107 US2: what an assistant writes arrives as ordinary content, live,
 * and says it was written with an assistant, wherever it is read.
 *
 * The writes go through the MCP endpoint as a stock client would send them;
 * what a second tab shows is the world's own pages, read as a member would.
 */
import type { Page } from "@playwright/test";

import { openAdminPage } from "./fixtures/admin";
import { connectAssistant, switchAssistantsOn } from "./fixtures/assistants";
import {
  graphql,
  registerAndCreateWorld,
  setWorldSystem,
  uniqueSuffix,
} from "./fixtures/helpers";
import {
  liftPauseAsOperator,
  pauseWorldAsOperator,
} from "./fixtures/playPause";
import { expect, test } from "./fixtures/test";

const CLIENT = "Claude";
const ASSISTANT_WROTE = 45;

/** A second tab on `path`, open before the write it is waiting for. */
async function watcher(page: Page, path: string): Promise<Page> {
  const tab = await page.context().newPage();
  await tab.goto(path);
  return tab;
}

async function assistantEvents(
  page: Page,
  worldId: string,
): Promise<{ kind: string; contentId: string; client: string }[]> {
  const result = await graphql<{
    data: {
      worldEventsSince: {
        events: { eventCode: number; tokenEvent: unknown }[];
      };
    };
  }>(
    page,
    `
      query E($worldId: UUID!) {
        worldEventsSince(worldId: $worldId, afterId: 0) {
          events {
            eventCode
            tokenEvent
          }
        }
      }
    `,
    { worldId },
  );
  return result.data.worldEventsSince.events
    .filter((event) => event.eventCode === ASSISTANT_WROTE)
    .map((event) =>
      typeof event.tokenEvent === "string"
        ? JSON.parse(event.tokenEvent)
        : event.tokenEvent,
    ) as { kind: string; contentId: string; client: string }[];
}

for (const system of ["dnd5e", "roll_for_shoes"] as const) {
  test(`an assistant's writes in a ${system} world arrive live and tagged`, async ({
    page,
    browser,
  }) => {
    test.setTimeout(180_000);
    await switchAssistantsOn(browser);

    const suffix = uniqueSuffix();
    const worldId = await registerAndCreateWorld(
      page,
      `Assistant Writes ${suffix}`,
      "e2eassistwrite",
    );
    await setWorldSystem(page, worldId, system);

    const assistant = await connectAssistant(
      page,
      "world:read lore:write characters:write items:write",
      [{ worldId, perspective: "game_master" }],
      CLIENT,
    );
    try {
      const loreTab = await watcher(page, `/world/${worldId}/lore`);
      const npcTab = await watcher(page, `/world/${worldId}/npcs`);
      const itemTab = await watcher(page, `/world/${worldId}/items`);
      await expect(loreTab.getByTestId("lore-destination")).toBeVisible({
        timeout: 15_000,
      });

      const lore = await assistant.callJson<{ id: string }>("createLoreEntry", {
        input: {
          worldId,
          title: `The Drowned Bell ${suffix}`,
          content: "It rings at low tide.",
        },
      });
      const npc = await assistant.callJson<{ id: string }>("createActor", {
        input: { worldId, label: `Ferryman ${suffix}`, isNpc: true },
      });
      const item = await assistant.callJson<{ id: string }>("createItem", {
        input: { worldId, name: `Salt Lantern ${suffix}` },
      });
      await assistant.callJson("addItemToInventory", {
        input: { actorId: npc.id, itemId: item.id, quantity: 1 },
      });
      const ability = await assistant.callJson<{ id: string }>(
        "createAbility",
        {
          input: {
            worldId,
            name: `Tide Call ${suffix}`,
            classification: "spell",
          },
        },
      );

      await test.step("each arrives in an open tab within 2 seconds", async () => {
        await expect(
          loreTab.getByTestId(`lore-tree-node-${lore.id}`),
        ).toBeVisible({ timeout: 2_000 });
        await expect(
          npcTab.getByTestId(`npc-catalog-row-${npc.id}`),
        ).toBeVisible({ timeout: 2_000 });
        await expect(
          itemTab.getByTestId(`item-catalog-row-${item.id}`),
        ).toBeVisible({ timeout: 2_000 });
      });

      await test.step("each is tagged where it is read", async () => {
        const expected = `AI-assisted, via ${CLIENT}, for`;
        for (const path of [
          `/world/${worldId}/lore/${lore.id}/view`,
          `/world/${worldId}/actor/${npc.id}/view`,
          `/world/${worldId}/item/${item.id}/view`,
          `/world/${worldId}/ability/${ability.id}/view`,
        ]) {
          await page.goto(path);
          await expect(page.getByTestId("ai-assisted-tag")).toContainText(
            expected,
            { timeout: 15_000 },
          );
        }
        await page.getByTestId("ai-assisted-tag").click();
        await expect(page.getByTestId("ai-assisted-tag-details")).toContainText(
          "Text pasted in by hand cannot be detected",
        );
      });

      await test.step("the event record has code 45 for each write", async () => {
        const events = await assistantEvents(page, worldId);
        const written = events.map(
          (event) => `${event.kind}:${event.contentId}`,
        );
        expect(written).toEqual(
          expect.arrayContaining([
            `lore_entry:${lore.id}`,
            `actor:${npc.id}`,
            `item:${item.id}`,
            `ability:${ability.id}`,
          ]),
        );
        expect(events.every((event) => event.client === CLIENT)).toBe(true);
      });

      await test.step("a person's edit shows who edited it", async () => {
        await graphql(
          page,
          `
            mutation U($input: UpdateLoreEntryInput!) {
              updateLoreEntry(input: $input) {
                id
              }
            }
          `,
          // A title edit: a content edit would need the revision it was
          // written against, which is not what this step is about.
          {
            input: {
              loreEntryId: lore.id,
              title: `The Drowned Bell, Rung ${suffix}`,
            },
          },
        );
        await page.goto(`/world/${worldId}/lore/${lore.id}/view`);
        await expect(page.getByTestId("ai-assisted-tag")).toContainText(
          "AI-assisted, edited by",
          { timeout: 15_000 },
        );
      });

      await test.step("text a person writes in is not tagged", async () => {
        const created = await graphql<{
          data: { createLoreEntry: { id: string } };
        }>(
          page,
          `
            mutation C($input: CreateLoreEntryInput!) {
              createLoreEntry(input: $input) {
                id
              }
            }
          `,
          {
            input: {
              worldId,
              title: `Pasted Notes ${suffix}`,
              content: "As an AI language model, I wrote this paragraph.",
            },
          },
        );
        await page.goto(
          `/world/${worldId}/lore/${created.data.createLoreEntry.id}/view`,
        );
        await expect(
          page.getByText(`Pasted Notes ${suffix}`).first(),
        ).toBeVisible({ timeout: 15_000 });
        await expect(page.getByTestId("ai-assisted-tag")).toHaveCount(0);
      });

      await test.step("a paused world refuses with its reason", async () => {
        const admin = await openAdminPage(browser);
        const grounds = `Paused for review ${suffix}`;
        const { pause } = await pauseWorldAsOperator(admin, worldId, grounds);
        try {
          const refused = await assistant.callTool("createLoreEntry", {
            input: { worldId, title: `While Paused ${suffix}` },
          });
          expect(refused.isError).toBe(true);
          expect(refused.content[0]?.text).toMatch(/paus/i);
        } finally {
          await liftPauseAsOperator(admin, pause.id, "Review done");
          await admin.context().close();
        }
      });
    } finally {
      await assistant.close();
    }
  });
}
