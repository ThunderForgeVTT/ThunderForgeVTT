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
 * Spec 116: the Generate dialog offers "Leave out" only when the connected
 * model uses it. With a model that ignores it (FLUX.1 [schnell]) the person
 * gets steering tips instead, a hint when they write "no X", and a request
 * that sends leave-out text anyway is made without it and says so.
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

async function openGenerate(page: Page, worldId: string, actorId: string) {
  await expect
    .poll(
      async () => {
        await page.goto(`/world/${worldId}/actor/${actorId}/edit`);
        return page.getByTestId("generate-image-actor-portrait").isEnabled();
      },
      { timeout: 30_000, intervals: [1_000] },
    )
    .toBe(true);
  await page.getByTestId("generate-image-actor-portrait").click();
  const dialog = page.getByTestId("generate-image-dialog");
  await expect(dialog).toBeVisible();
  return dialog;
}

interface Job {
  id: string;
  notice: string | null;
  generation: { negativePrompt: string; negativePromptUsed: boolean | null };
}

test("a model that ignores leave-out text gets tips, a hint, and an honest job", async ({
  page,
  baseURL,
}) => {
  const worldId = await registerAndCreateWorld(page, "Leave Out Ignored");
  const actorId = await createActor(page, worldId, "Brannoc");
  const key = await createKey(page, "e2e flux");
  worker = startWorker(baseURL!, key, { negativePrompt: "ignored" });

  const dialog = await openGenerate(page, worldId, actorId);
  await dialog.getByRole("button", { name: "More options" }).click();
  await expect(dialog.getByTestId("generate-image-negative")).toHaveCount(0);
  const tips = dialog.getByTestId("generate-image-prompt-tips");
  await expect(tips).toContainText("cannot leave things out");
  await expect(tips.locator("li")).toHaveCount(3);

  const prompt = dialog.getByTestId("generate-image-prompt");
  await prompt.fill("a dwarf smith");
  await expect(dialog.getByTestId("generate-image-negation-hint")).toHaveCount(
    0,
  );
  await prompt.fill("a dwarf smith, no beard");
  await expect(
    dialog.getByTestId("generate-image-negation-hint"),
  ).toContainText("“no”");
  // Only a hint: Generate still works.
  await expect(dialog.getByTestId("generate-image-submit")).toBeEnabled();
  await page.keyboard.press("Escape");

  // An assistant or script sending leave-out text anyway: made, kept, said.
  const asked = await graphql<{ data: { generateImage: Job } }>(
    page,
    `
      mutation ($input: GenerateImageInput!) {
        generateImage(input: $input) {
          id
          notice
          generation {
            negativePrompt
            negativePromptUsed
          }
        }
      }
    `,
    {
      input: {
        target: { kind: "ACTOR", id: actorId, role: "portrait" },
        prompt: "a dwarf smith",
        negativePrompt: "beard",
      },
    },
  );
  const job = asked.data.generateImage;
  expect(job.generation.negativePrompt).toBe("beard");
  expect(job.generation.negativePromptUsed).toBe(false);
  expect(job.notice).toContain("not used");
});

test("a model that honours leave-out text gets the field", async ({
  page,
  baseURL,
}) => {
  const worldId = await registerAndCreateWorld(page, "Leave Out Honoured");
  const actorId = await createActor(page, worldId, "Ysolde");
  const key = await createKey(page, "e2e qwen");
  await stopWorker(worker);
  worker = startWorker(baseURL!, key, { negativePrompt: "honoured" });

  const dialog = await openGenerate(page, worldId, actorId);
  await dialog.getByRole("button", { name: "More options" }).click();
  await expect(dialog.getByTestId("generate-image-negative")).toBeVisible();
  await expect(dialog.getByTestId("generate-image-prompt-tips")).toHaveCount(0);
  await expect(
    dialog.getByTestId("generate-image-negative-unknown"),
  ).toHaveCount(0);
  await dialog.getByTestId("generate-image-prompt").fill("a knight, no helmet");
  await expect(dialog.getByTestId("generate-image-negation-hint")).toHaveCount(
    0,
  );
});
