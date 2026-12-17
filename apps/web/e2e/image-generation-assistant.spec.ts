import type { ChildProcess } from "node:child_process";
import { expect, test } from "./fixtures/test";
import { graphql, registerAndCreateWorld } from "./fixtures/helpers";
import { connectAssistant, switchAssistantsOn } from "./fixtures/assistants";
import {
  createKey,
  flagOnForSpec,
  startWorker,
  stopWorker,
  workerBuilt,
  workerBinary,
} from "./fixtures/localAi";

/**
 * Spec 112 US3: a Game Master's assistant asks for a lore entry's cover,
 * follows it and uses it, on the GM's own local AI suite; the record says
 * which assistant asked.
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
  await switchAssistantsOn(browser);
});

test.afterAll(async () => {
  await stopWorker(worker);
  if (restore) await restore();
});

interface Job {
  id: string;
  state: string;
}

test("an assistant generates a lore cover and uses it", async ({
  page,
  baseURL,
}) => {
  const worldId = await registerAndCreateWorld(page, "Assisted Pictures");
  const created = await graphql<{ data: { createLoreEntry: { id: string } } }>(
    page,
    `
      mutation ($input: CreateLoreEntryInput!) {
        createLoreEntry(input: $input) {
          id
        }
      }
    `,
    { input: { worldId, title: "The Salt Road", content: "Old and long." } },
  );
  const entryId = created.data.createLoreEntry.id;
  const key = await createKey(page, "e2e assistant desktop");
  worker = startWorker(baseURL!, key);

  const assistant = await connectAssistant(
    page,
    "world:read images:generate",
    [{ worldId, perspective: "game_master" }],
    "E2E Assistant",
  );
  const tools = (await assistant.listTools()).map((t) => t.name);
  expect(tools).toEqual(
    expect.arrayContaining([
      "generateImage",
      "imageGenerationJob",
      "acceptGeneratedImage",
    ]),
  );

  // The worker says hello within a beat or two; until then the assistant
  // is told to connect one.
  let asked: { generateImage: Job } | null = null;
  await expect
    .poll(
      async () => {
        try {
          asked = await assistant.callJson<{ generateImage: Job }>(
            "generateImage",
            {
              input: {
                target: { kind: "LORE_ENTRY", id: entryId, role: "cover" },
                prompt: "a long road between salt flats",
              },
            },
          );
          return true;
        } catch {
          return false;
        }
      },
      { timeout: 30_000, intervals: [1_000] },
    )
    .toBe(true);
  const jobId = asked!.generateImage.id;

  let state = asked!.generateImage.state;
  for (let i = 0; i < 10 && state !== "FINISHED"; i += 1) {
    const seen = await assistant.callJson<{ imageGenerationJob: Job }>(
      "imageGenerationJob",
      { id: jobId, waitSeconds: 10 },
    );
    state = seen.imageGenerationJob.state;
  }
  expect(state).toBe("FINISHED");

  const used = await assistant.callJson<{
    acceptGeneratedImage: { attached: boolean };
  }>("acceptGeneratedImage", { jobId });
  expect(used.acceptGeneratedImage.attached).toBe(true);
  await assistant.close();

  await page.goto(`/world/${worldId}/lore/${entryId}/view`);
  const mark = page.getByTestId("lore-view-cover-generated");
  await expect(mark).toBeVisible();
  await mark.click();
  await expect(
    page.getByTestId("lore-view-cover-generated-details"),
  ).toContainText("through E2E Assistant");
});
