import type { ChildProcess } from "node:child_process";
import { request as playwrightRequest } from "@playwright/test";
import { expect, test } from "./fixtures/test";
import { graphql, registerAndCreateWorld } from "./fixtures/helpers";
import { connectAssistant, switchAssistantsOn } from "./fixtures/assistants";
import {
  createKey,
  flagOnForSpec,
  REFERENCES_FLAG,
  startWorker,
  stopWorker,
  workerBuilt,
  workerBinary,
} from "./fixtures/localAi";

/**
 * Spec 129 US4: an assistant gives a character a reference sheet, looks at
 * it, and paints a portrait from it, with no screen involved.
 */

const restores: (() => Promise<void>)[] = [];
let worker: ChildProcess | null = null;

test.describe.configure({ mode: "serial" });

test.beforeAll(async ({ browser }) => {
  test.skip(
    !workerBuilt(),
    `build the worker first: cargo build -p thunderforge-local-ai (${workerBinary()})`,
  );
  for (const flag of [undefined, REFERENCES_FLAG]) {
    const on = await flagOnForSpec(browser, flag);
    test.skip(on.fixed, "a switch is fixed by the environment");
    restores.push(on.restore);
  }
  await switchAssistantsOn(browser);
});

test.afterAll(async () => {
  await stopWorker(worker);
  for (const restore of restores.reverse()) await restore();
});

interface Job {
  id: string;
  state: string;
  references: { version: number }[];
}

interface Sheet {
  subject: string | null;
  depictedAs: string | null;
  picture: { versionId: string; version: number } | null;
}

test("an assistant draws a sheet, looks at it and paints a portrait from it", async ({
  page,
  baseURL,
}) => {
  const worldId = await registerAndCreateWorld(page, "Assisted Faces");
  const created = await graphql<{ data: { createActor: { id: string } } }>(
    page,
    `
      mutation ($input: CreateActorInput!) {
        createActor(input: $input) {
          id
        }
      }
    `,
    { input: { worldId, label: "Maren Vale", isNpc: false } },
  );
  const actorId = created.data.createActor.id;
  worker = startWorker(baseURL!, await createKey(page, "e2e assisted sheets"));
  const assistant = await connectAssistant(
    page,
    "world:read images:generate",
    [{ worldId, perspective: "game_master" }],
    "E2E Assistant",
  );

  /** Asks until a generator is there to ask, and waits for the picture. */
  async function draw(input: Record<string, unknown>): Promise<Job> {
    const asked: Job[] = [];
    await expect
      .poll(
        async () => {
          try {
            asked.push(
              await assistant.callJson<Job>("generateImage", { input }),
            );
            return true;
          } catch {
            return false;
          }
        },
        { timeout: 30_000, intervals: [1_000] },
      )
      .toBe(true);
    let job = asked[0];
    for (let i = 0; i < 10 && job.state !== "FINISHED"; i += 1) {
      job = await assistant.callJson<Job>("imageGenerationJob", {
        id: job.id,
        waitSeconds: 10,
      });
    }
    expect(job.state).toBe("FINISHED");
    return job;
  }

  const drawn = await draw({
    target: { kind: "ACTOR_SHEET", id: actorId },
    subject: "a tall woman in dented silver plate",
    depictedAs: "WOMAN",
    prompt: "grey cloak, a scar over one eye",
  });
  const before = await assistant.callJson<Sheet>("actorReferenceSheet", {
    actorId,
  });
  expect(before.picture).toBeNull();
  await assistant.callJson("acceptGeneratedImage", { jobId: drawn.id });
  const sheet = await assistant.callJson<Sheet>("actorReferenceSheet", {
    actorId,
  });
  expect(sheet.subject).toBe("a tall woman in dented silver plate");
  expect(sheet.depictedAs).toBe("WOMAN");
  expect(sheet.picture?.version).toBe(1);

  // No session, no cookie: the link is the credential, once.
  const link = await assistant.callJson<{ url: string }>(
    "pictureReferenceLink",
    { versionId: sheet.picture!.versionId },
  );
  const stranger = await playwrightRequest.newContext();
  const url = new URL(link.url, baseURL).toString();
  const first = await stranger.get(url);
  expect(first.status()).toBe(200);
  expect(first.headers()["content-type"]).toBe("image/webp");
  expect((await stranger.get(url)).status()).toBe(404);
  await stranger.dispose();

  const portrait = await draw({
    target: { kind: "ACTOR", id: actorId, role: "portrait" },
    prompt: "by the fire",
    references: [{ kind: "SHEET", id: actorId }],
  });
  expect(portrait.references).toEqual([
    expect.objectContaining({ version: 1 }),
  ]);
  await assistant.callJson("acceptGeneratedImage", { jobId: portrait.id });
  await assistant.close();
});
