/**
 * Spec 107 US1: an assistant reads a world as the Game Master who granted
 * it, and nothing else.
 *
 * The tools come from the schema's `@mcp` fields, so the list is compared
 * with the read fields tagged today; what the assistant reads is compared
 * with what the world's own pages show the same person.
 */
import type { Page } from "@playwright/test";

import { connectAssistant, switchAssistantsOn } from "./fixtures/assistants";
import { createNpcViaCompendium } from "./fixtures/content";
import {
  graphql,
  registerAndCreateWorld,
  setWorldSystem,
  uniqueSuffix,
} from "./fixtures/helpers";
import { expect, test } from "./fixtures/test";

/** Every field tagged `world:read` (T034). */
const READ_TOOLS = [
  "ability",
  "abilityVocabulary",
  "actorAbilities",
  "actorDeclaredValues",
  "actorImages",
  "actorImports",
  "actorInventory",
  "actorSheet",
  "actorStagedLinks",
  "actorSystemData",
  "actorsGallery",
  "actorsOfLoreEntry",
  "assistantWorlds",
  "compendium",
  "compendiumEntries",
  "item",
  "itemAbilities",
  "loreAutoLink",
  "loreAutoLinks",
  "loreEntriesByIds",
  "loreEntry",
  "loreEntryById",
  "loreEntryImages",
  "loreEntryIndex",
  "loreEntryRelationships",
  "loreEntryRevisions",
  "loreEntrySection",
  "loreImportSource",
  "loreLinkPreview",
  "loreLinkProposals",
  "loreLinkTargets",
  "loreRevisionDiff",
  "loreSecrets",
  "loreUnlinkedMentions",
  "loreUpkeep",
  "myLoreNote",
  "objective",
  "objectiveTags",
  "reportGeneratedPicture",
  "scene",
  "sceneImages",
  "scenes",
  "searchActors",
  "searchLoreEntries",
  "stagedContent",
  "suggestAbilityName",
  "suggestItemName",
  "systemItemProperties",
  "world",
  "worldAbilities",
  "worldActors",
  "worldBookList",
  "worldCalendar",
  "worldCollections",
  "worldCompendiumEntries",
  "worldImages",
  "worldItems",
  "worldLoreEntries",
  "worldLoreGraph",
  "worldLoreKinds",
  "worldLorePins",
  "worldLoreRelationshipTypes",
  "worldObjectives",
  "worldRulesCoverage",
  "worldSessionRecaps",
  "worldSystemConditions",
];

async function createLore(
  page: Page,
  worldId: string,
  title: string,
): Promise<string> {
  const result = await graphql<{ data: { createLoreEntry: { id: string } } }>(
    page,
    `
      mutation C($input: CreateLoreEntryInput!) {
        createLoreEntry(input: $input) {
          id
        }
      }
    `,
    { input: { worldId, title, content: "Told by the ferryman." } },
  );
  return result.data.createLoreEntry.id;
}

for (const system of ["dnd5e", "roll_for_shoes"] as const) {
  test(`a Game Master's assistant reads a ${system} world as they do, and only it`, async ({
    page,
    browser,
  }) => {
    test.setTimeout(120_000);
    await switchAssistantsOn(browser);

    const suffix = uniqueSuffix();
    const worldId = await registerAndCreateWorld(
      page,
      `Assistant Reads ${suffix}`,
      "e2eassistread",
    );
    await setWorldSystem(page, worldId, system);
    const lore = [
      await createLore(page, worldId, `The Drowned Bell ${suffix}`),
      await createLore(page, worldId, `Salt Debts ${suffix}`),
    ];
    const npc = await createNpcViaCompendium(
      page,
      worldId,
      `Ferryman ${suffix}`,
    );

    // Another person's world, for the refusal.
    const otherContext = await browser.newContext();
    const otherPage = await otherContext.newPage();
    const otherWorld = await registerAndCreateWorld(
      otherPage,
      `Not Granted ${suffix}`,
      "e2eassistother",
    );
    await otherContext.close();

    const assistant = await connectAssistant(page, "world:read", [
      { worldId, perspective: "game_master" },
    ]);
    try {
      await test.step("it lists exactly the read tools", async () => {
        const names = (await assistant.listTools()).map((t) => t.name).sort();
        expect(names).toEqual(READ_TOOLS);
        expect(assistant.instructions).toContain(
          `(id ${worldId}): as Game Master`,
        );
      });

      await test.step("its lore is the lore page's", async () => {
        const worldLoreEntries = await assistant.callJson<
          { id: string; title: string }[]
        >("worldLoreEntries", { worldId });
        expect(worldLoreEntries.map((e) => e.id).sort()).toEqual(
          [...lore].sort(),
        );
        await page.goto(`/world/${worldId}/lore`);
        for (const id of lore) {
          await expect(page.getByTestId(`lore-tree-node-${id}`)).toBeVisible({
            timeout: 15_000,
          });
        }
      });

      await test.step("its characters are the Actors page's", async () => {
        const worldActors = await assistant.callJson<{ id: string }[]>(
          "worldActors",
          { worldId },
        );
        expect(worldActors.map((a) => a.id)).toContain(npc);
        await page.goto(`/world/${worldId}/actors`);
        await expect(page.getByTestId(`actor-${npc}`)).toBeVisible({
          timeout: 15_000,
        });
      });

      await test.step("another world is refused, by the id sent", async () => {
        const result = await assistant.callTool("worldLoreEntries", {
          worldId: otherWorld,
        });
        expect(result.isError).toBe(true);
        expect(result.content[0]?.text).toBe(
          `refused: ${otherWorld} is not one of this connection's worlds`,
        );
      });

      await test.step("a bad argument is named", async () => {
        const result = await assistant.callTool("worldLoreEntries", {
          worldId,
          bogus: 1,
        });
        expect(result.isError).toBe(true);
        expect(result.content[0]?.text).toContain("`bogus`");
      });
    } finally {
      await assistant.close();
    }
  });
}
