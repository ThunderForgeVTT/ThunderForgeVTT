import type { ChildProcess } from "node:child_process";
import { expect, test } from "./fixtures/test";
import { registerAndCreateWorld } from "./fixtures/helpers";
import {
  createKey,
  flagOnForSpec,
  startWorker,
  stopWorker,
  workerBuilt,
  workerBinary,
} from "./fixtures/localAi";

/**
 * Spec 112 US1 and US2: a world's header is generated and used from its
 * slot, at the slot's shape; a discarded picture changes nothing. (A lore
 * cover is in image-generation-provenance; a scene's art is proven by the
 * server tests, its button living on the board.)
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

test("a world header is generated wide and used; a discarded one changes nothing", async ({
  page,
  baseURL,
}) => {
  const worldId = await registerAndCreateWorld(page, "Generated Headers");
  const key = await createKey(page, "e2e targets desktop");
  worker = startWorker(baseURL!, key);

  await page.goto(`/world/${worldId}/settings/system`);
  const card = page.getByTestId("world-look-card");
  await expect(card.getByTestId("world-look-empty-header")).toBeVisible();
  const generate = card.getByTestId("generate-image-world-header");
  await expect(generate).toBeEnabled({ timeout: 30_000 });

  // Discard: nothing lands.
  await generate.click();
  const dialog = page.getByTestId("generate-image-dialog");
  await expect(dialog.getByTestId("generate-image-shape")).toHaveValue("WIDE");
  await dialog.getByTestId("generate-image-prompt").fill("a stormy coast");
  await dialog.getByTestId("generate-image-submit").click();
  await expect(dialog.getByTestId("generate-image-candidate")).toBeVisible({
    timeout: 30_000,
  });
  await dialog.getByTestId("generate-image-discard").click();
  await expect(dialog.getByTestId("generate-image-candidate")).toHaveCount(0);
  await page.keyboard.press("Escape");
  await expect(dialog).toBeHidden();
  await expect(card.getByTestId("world-look-empty-header")).toBeVisible();

  // Use this: the header is set, and marked as generated.
  await generate.click();
  await dialog.getByTestId("generate-image-prompt").fill("a calm harbour");
  await dialog.getByTestId("generate-image-submit").click();
  await expect(dialog.getByTestId("generate-image-candidate")).toBeVisible({
    timeout: 30_000,
  });
  await dialog.getByTestId("generate-image-accept").click();
  await expect(dialog).toBeHidden();
  await expect(card.getByTestId("world-look-preview-header")).toBeVisible({
    timeout: 15_000,
  });
  await expect(card.getByTestId("world-look-generated-header")).toBeVisible();
});
