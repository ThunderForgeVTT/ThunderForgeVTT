import type { ChildProcess } from "node:child_process";
import { expect, test, type Page } from "./fixtures/test";
import { graphql, registerAndCreateWorld } from "./fixtures/helpers";
import {
  createKey,
  flagOnForSpec,
  startWorker,
  stopWorker,
  workerBuilt,
  workerBinary,
} from "./fixtures/localAi";

/**
 * Spec 112 US1: a Game Master generates a character's portrait on their own
 * local AI suite, sees it made, and uses it; nothing changes until they do.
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

async function createActor(page: Page, worldId: string, label: string) {
  const result = await graphql<{ data: { createActor: { id: string } } }>(
    page,
    `
      mutation ($input: CreateActorInput!) {
        createActor(input: $input) {
          id
        }
      }
    `,
    { input: { worldId, label, isNpc: false } },
  );
  return result.data.createActor.id;
}

test("a portrait is generated on the GM's own suite and used", async ({
  page,
  baseURL,
}) => {
  const worldId = await registerAndCreateWorld(page, "Generated Portraits");
  const actorId = await createActor(page, worldId, "Wren Ashdown");

  // Nothing connected: Generate is there, disabled, saying how to connect.
  await page.goto(`/world/${worldId}/actor/${actorId}/edit`);
  const generate = page.getByTestId("generate-image-actor-portrait");
  await expect(generate).toBeDisabled();
  await expect(
    page.getByTestId("generate-image-actor-portrait-why"),
  ).toContainText("Profile → Local AI suite");

  const key = await createKey(page, "e2e desktop");
  worker = startWorker(baseURL!, key);
  await expect
    .poll(
      async () => {
        await page.reload();
        return page.getByTestId("generate-image-actor-portrait").isEnabled();
      },
      { timeout: 30_000, intervals: [1_000] },
    )
    .toBe(true);

  await page.getByTestId("generate-image-actor-portrait").click();
  const dialog = page.getByTestId("generate-image-dialog");
  await expect(dialog).toBeVisible();
  await dialog.getByTestId("generate-image-prompt").fill("a weathered ranger");
  await expect(dialog.getByTestId("generate-image-shape")).toHaveValue(
    "PORTRAIT",
  );
  await dialog.getByTestId("generate-image-submit").click();

  // Made, shown, and not on the character yet.
  await expect(dialog.getByTestId("generate-image-candidate")).toBeVisible({
    timeout: 30_000,
  });
  await expect(page.getByTestId("actor-imagery-preview-portrait")).toHaveCount(
    0,
  );

  await dialog.getByTestId("generate-image-accept").click();
  await expect(dialog).toBeHidden();
  await expect(page.getByTestId("actor-imagery-preview-portrait")).toBeVisible({
    timeout: 15_000,
  });
});

test("cancelling a picture in the making stops it", async ({
  page,
  baseURL,
}) => {
  const worldId = await registerAndCreateWorld(page, "Cancelled Portraits");
  const actorId = await createActor(page, worldId, "Odo");
  const key = await createKey(page, "e2e laptop");
  await stopWorker(worker);
  worker = startWorker(baseURL!, key);
  await page.goto(`/world/${worldId}/actor/${actorId}/edit`);
  const generate = page.getByTestId("generate-image-actor-token");
  await expect(generate).toBeEnabled({ timeout: 30_000 });
  await generate.click();
  const dialog = page.getByTestId("generate-image-dialog");
  await dialog.getByTestId("generate-image-prompt").fill("a round token");
  await dialog.getByTestId("generate-image-submit").click();
  await dialog.getByTestId("generate-image-cancel").click();
  await expect(dialog.getByTestId("generate-image-ended")).toBeVisible();
  await expect(page.getByTestId("actor-imagery-preview-token")).toHaveCount(0);
});
