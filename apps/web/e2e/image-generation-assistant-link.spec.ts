import type { ChildProcess } from "node:child_process";
import { request as playwrightRequest } from "@playwright/test";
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
 * Spec 117 US4: an assistant looks at a finished picture before using it,
 * through a link fetched once with no other credential.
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

test("an assistant looks at a picture once through its link", async ({
  page,
  baseURL,
}) => {
  const worldId = await registerAndCreateWorld(page, "Picture Links");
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
  const key = await createKey(page, "e2e link desktop");
  worker = startWorker(baseURL!, key);

  const assistant = await connectAssistant(
    page,
    "world:read images:generate",
    [{ worldId, perspective: "game_master" }],
    "E2E Assistant",
  );

  let asked: Job | null = null;
  await expect
    .poll(
      async () => {
        try {
          asked = await assistant.callJson<Job>("generateImage", {
            input: {
              target: { kind: "LORE_ENTRY", id: entryId, role: "cover" },
              prompt: "a long road between salt flats",
            },
          });
          return true;
        } catch {
          return false;
        }
      },
      { timeout: 30_000, intervals: [1_000] },
    )
    .toBe(true);
  const jobId = (asked as unknown as Job).id;
  let state = (asked as unknown as Job).state;
  for (let i = 0; i < 10 && state !== "FINISHED"; i += 1) {
    state = (
      await assistant.callJson<Job>("imageGenerationJob", {
        id: jobId,
        waitSeconds: 10,
      })
    ).state;
  }
  expect(state).toBe("FINISHED");

  const link = await assistant.callJson<{ url: string; expiresAt: string }>(
    "imageCandidateLink",
    { jobId },
  );
  expect(link.url).toContain("/api/image-candidate-links/");

  // No session, no cookie: the link is the credential, once.
  const stranger = await playwrightRequest.newContext();
  const url = new URL(link.url, baseURL).toString();
  const first = await stranger.get(url);
  expect(first.status()).toBe(200);
  expect(first.headers()["content-type"]).toMatch(/^image\//);
  expect((await first.body()).length).toBeGreaterThan(0);
  expect((await stranger.get(url)).status()).toBe(404);

  // Used, the picture is no longer waiting: no new link.
  await assistant.callJson("acceptGeneratedImage", { jobId });
  const after = await assistant.callTool("imageCandidateLink", { jobId });
  expect(after.isError).toBe(true);
  await stranger.dispose();
  await assistant.close();
});
