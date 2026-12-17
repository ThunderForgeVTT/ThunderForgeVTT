import type { ChildProcess } from "node:child_process";
import { expect, test } from "./fixtures/test";
import {
  graphql,
  inviteAndJoinAsPlayer,
  registerAndCreateWorld,
} from "./fixtures/helpers";
import {
  createKey,
  flagOnForSpec,
  startWorker,
  stopWorker,
  workerBuilt,
  workerBinary,
} from "./fixtures/localAi";

/**
 * Spec 112 US3 and US5: a Game Master generates a lore entry's cover and
 * uses it. The GM can open how it was made and generate again from it; a
 * player sees that it was generated, and nothing more.
 */

let restore: (() => Promise<void>) | null = null;
let worker: ChildProcess | null = null;

test.describe.configure({ mode: "serial" });

test.beforeAll(async ({ browser }) => {
  test.skip(
    !workerBuilt(),
    `build the worker first: cargo build -p thunderforge-local-ai (${workerBinary()})`,
  );
  const on = await flagOnForSpec(browser);
  test.skip(on.fixed, "feature.image_generation is fixed by the environment");
  restore = on.restore;
});

test.afterAll(async () => {
  await stopWorker(worker);
  if (restore) await restore();
});

test("a generated cover carries its record for the GM and only the mark for a player", async ({
  page,
  browser,
  baseURL,
}) => {
  const worldId = await registerAndCreateWorld(page, "Generated Lore");
  const created = await graphql<{ data: { createLoreEntry: { id: string } } }>(
    page,
    `
      mutation ($input: CreateLoreEntryInput!) {
        createLoreEntry(input: $input) {
          id
        }
      }
    `,
    {
      input: { worldId, title: "The Drowned Bell", content: "It still rings." },
    },
  );
  const entryId = created.data.createLoreEntry.id;
  const key = await createKey(page, "e2e lore desktop");
  worker = startWorker(baseURL!, key);

  await page.goto(`/world/${worldId}/lore/${entryId}/edit`);
  const generate = page.getByTestId("generate-image-lore_entry-cover");
  await expect(generate).toBeEnabled({ timeout: 30_000 });
  await generate.click();
  const dialog = page.getByTestId("generate-image-dialog");
  await expect(dialog.getByTestId("generate-image-shape")).toHaveValue("WIDE");
  await dialog
    .getByTestId("generate-image-prompt")
    .fill("a bronze bell under green water");
  await dialog.getByTestId("generate-image-submit").click();
  await expect(dialog.getByTestId("generate-image-candidate")).toBeVisible({
    timeout: 30_000,
  });
  await dialog.getByTestId("generate-image-accept").click();
  await expect(dialog).toBeHidden();

  // The Game Master: the mark opens the record, and "Generate again" opens
  // the dialog with the same description.
  const mark = page.getByTestId("lore-cover-generated");
  await expect(mark).toBeVisible({ timeout: 15_000 });
  await mark.click();
  await expect(page.getByTestId("lore-cover-generated-prompt")).toHaveText(
    "a bronze bell under green water",
  );
  await page.getByTestId("lore-cover-generated-again").click();
  await expect(dialog).toBeVisible();
  await expect(dialog.getByTestId("generate-image-prompt")).toHaveValue(
    "a bronze bell under green water",
  );
  await page.keyboard.press("Escape");

  await page.goto(`/world/${worldId}/lore/${entryId}/view`);
  await expect(page.getByTestId("lore-view-cover-generated")).toBeVisible();

  // A player: the mark, as a plain badge, with no record behind it.
  const player = await inviteAndJoinAsPlayer(browser, page, worldId);
  await player.goto(`/world/${worldId}/lore/${entryId}/view`);
  const seen = player.getByTestId("lore-view-cover-generated");
  await expect(seen).toBeVisible();
  await expect(seen).toHaveText("Generated");
  await seen.click();
  await expect(
    player.getByTestId("lore-view-cover-generated-details"),
  ).toHaveCount(0);
  const record = await graphql<{
    data: {
      loreEntryImages: { generated: boolean; generation: unknown }[];
    };
  }>(
    player,
    `
      query ($id: UUID!) {
        loreEntryImages(loreEntryId: $id) {
          generated
          generation {
            prompt
          }
        }
      }
    `,
    { id: entryId },
  );
  expect(record.data.loreEntryImages).toContainEqual({
    generated: true,
    generation: null,
  });
  await player.context().close();
});
