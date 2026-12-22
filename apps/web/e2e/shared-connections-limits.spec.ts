import type { ChildProcess } from "node:child_process";
import { expect, test } from "./fixtures/test";
import {
  flagOnForSpec,
  stopWorker,
  workerBinary,
  workerBuilt,
} from "./fixtures/localAi";
import {
  gql,
  idOf,
  openPortraitGenerate,
  refused,
  setTable,
  share,
} from "./fixtures/sharedConnections";

/**
 * Spec 125 US3 and US4: the sharer's limits, pause and stop.
 *
 * US3: a cap of one a day and their own characters only. B's second
 * request is refused, saying when it resets, and the Generate dialog says
 * the limit is reached and when it resets; B asking for a lore entry's cover is refused,
 * naming what may be asked for.
 *
 * US4: A pauses: B is refused as paused; A resumes: it works. A stops with
 * B's request queued: B is told sharing stopped before it got to it.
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

/** How the share stands for the caller, from imageGenerationStatus. */
async function generatorOf(
  page: Parameters<typeof gql>[0],
  worldId: string,
  shareId: string,
): Promise<{ state: string; resetsAt: string | null }> {
  const { imageGenerationStatus } = await gql<{
    imageGenerationStatus: {
      generators: {
        shareId: string | null;
        state: string;
        resetsAt: string | null;
      }[];
    };
  }>(
    page,
    `query ($worldId: UUID!) {
      imageGenerationStatus(worldId: $worldId) {
        generators { shareId state resetsAt }
      }
    }`,
    { worldId },
  );
  const found = imageGenerationStatus.generators.find(
    (g) => g.shareId === shareId,
  );
  if (!found) throw new Error("the share is not among the caller's generators");
  return found;
}

const GENERATE = `mutation ($input: GenerateImageInput!) {
  generateImage(input: $input) { id state }
}`;

test("a share's cap and target scope hold, and pausing and stopping it work", async ({
  page,
  browser,
  baseURL,
}) => {
  test.setTimeout(240_000);
  const table = await setTable(page, browser, baseURL!, "Limits Table");
  worker = table.worker;
  const { player, worldId, actorId } = table;
  const shareId = await share(page, table.keyId, worldId, {
    runMode: "AT_ONCE",
    dailyCap: 1,
    targets: "OWN_CHARACTERS",
    sharerFirst: true,
  });

  await test.step("US3: B's first picture is made; the second is refused with when it resets", async () => {
    const dialog = await openPortraitGenerate(player, worldId, actorId);
    await dialog.getByTestId("generate-image-prompt").fill("a lantern bearer");
    await dialog.getByTestId("generate-image-submit").click();
    await expect(dialog.getByTestId("generate-image-candidate")).toBeVisible({
      timeout: 40_000,
    });
    await dialog.getByTestId("generate-image-accept").click();
    await expect(dialog).toBeHidden();

    // Owner, 2026-12-22: Generate stays offered while the share is listed,
    // and the dialog says why it cannot be used now.
    await expect
      .poll(async () => (await generatorOf(player, worldId, shareId)).state, {
        timeout: 15_000,
      })
      .toBe("AT_LIMIT");
    const atLimit = await openPortraitGenerate(player, worldId, actorId);
    await expect(
      atLimit.getByTestId("generate-image-unavailable"),
    ).toContainText(/Limit reached, resets at \d\d:\d\d/);
    await expect(atLimit.getByTestId("generate-image-submit")).toBeDisabled();
    await player.keyboard.press("Escape");
    await expect(atLimit).toBeHidden();
    const answer = await refused(player, GENERATE, {
      input: {
        target: { kind: "ACTOR", id: actorId, role: "portrait" },
        prompt: "a second lantern bearer",
        shareId,
      },
    });
    expect(answer.code).toBe("SHARE_DAILY_CAP");
  });

  await test.step("US3: a lore entry's cover is not one of B's characters", async () => {
    const { createLoreEntry } = await gql<{ createLoreEntry: { id: string } }>(
      page,
      `mutation ($input: CreateLoreEntryInput!) { createLoreEntry(input: $input) { id } }`,
      { input: { worldId, title: "The Old Mill", content: "x" } },
    );
    await gql(
      page,
      `mutation ($input: SetLorePermissionInput!) {
        setLorePermission(input: $input) { level }
      }`,
      {
        input: {
          loreEntryId: createLoreEntry.id,
          userId: await idOf(player),
          level: "EDITOR",
        },
      },
    );
    const answer = await refused(player, GENERATE, {
      input: {
        target: { kind: "LORE_ENTRY", id: createLoreEntry.id, role: "cover" },
        prompt: "an old mill",
        shareId,
      },
    });
    expect(answer.code).toBe("SHARE_TARGET");
    expect(answer.message).toContain(
      "your own characters' portraits and tokens",
    );
  });

  // The cap is lifted for the rest, so only pausing and stopping refuse.
  await gql(
    page,
    `mutation ($shareId: UUID!, $rules: ConnectionShareRulesInput) {
      updateConnectionShare(shareId: $shareId, rules: $rules) { id }
    }`,
    {
      shareId,
      rules: {
        runMode: "AT_ONCE",
        dailyCap: null,
        targets: "OWN_CHARACTERS",
        sharerFirst: true,
      },
    },
  );

  await test.step("US4: paused, B is refused as paused; resumed, it works", async () => {
    await page.goto("/settings/connections#local-ai");
    await page.getByTestId(`share-pause-${shareId}`).click();
    await expect(page.getByTestId(`share-row-${shareId}`)).toContainText(
      "paused",
    );
    const answer = await refused(player, GENERATE, {
      input: {
        target: { kind: "ACTOR", id: actorId, role: "portrait" },
        prompt: "while paused",
        shareId,
      },
    });
    expect(answer.code).toBe("SHARE_PAUSED");
    expect(answer.message).toContain("paused");
    await expect
      .poll(async () => (await generatorOf(player, worldId, shareId)).state, {
        timeout: 15_000,
      })
      .toBe("PAUSED");
    const paused = await openPortraitGenerate(player, worldId, actorId);
    await expect(paused.getByTestId("generate-image-unavailable")).toHaveText(
      `Paused by ${table.sharerName}`,
    );
    await expect(paused.getByTestId("generate-image-submit")).toBeDisabled();
    await player.keyboard.press("Escape");
    await expect(paused).toBeHidden();

    await page.getByTestId(`share-pause-${shareId}`).click();
    await expect(page.getByTestId(`share-pause-${shareId}`)).toHaveText(
      "Pause",
    );
    const { generateImage } = await gql<{ generateImage: { id: string } }>(
      player,
      GENERATE,
      {
        input: {
          target: { kind: "ACTOR", id: actorId, role: "portrait" },
          prompt: "after resuming",
          shareId,
        },
      },
    );
    await expect
      .poll(
        async () =>
          (
            await gql<{ imageGenerationJob: { state: string } }>(
              player,
              `query ($id: UUID!) { imageGenerationJob(id: $id) { state } }`,
              { id: generateImage.id },
            )
          ).imageGenerationJob.state,
        { timeout: 40_000 },
      )
      .toBe("FINISHED");
    await gql(
      player,
      `mutation ($jobId: UUID!) { discardGeneratedImage(jobId: $jobId) { id } }`,
      { jobId: generateImage.id },
    );
  });

  await test.step("US4: stopped with B's request queued, B is told", async () => {
    // A request to an offline generator is refused, so B's request is
    // kept waiting by approval instead: a waiting job, not yet started.
    await gql(
      page,
      `mutation ($shareId: UUID!, $rules: ConnectionShareRulesInput) {
        updateConnectionShare(shareId: $shareId, rules: $rules) { id }
      }`,
      {
        shareId,
        rules: {
          runMode: "WAITS_FOR_APPROVAL",
          dailyCap: null,
          targets: "OWN_CHARACTERS",
          sharerFirst: true,
        },
      },
    );
    const { generateImage } = await gql<{ generateImage: { id: string } }>(
      player,
      GENERATE,
      {
        input: {
          target: { kind: "ACTOR", id: actorId, role: "portrait" },
          prompt: "queued, then stopped",
          shareId,
        },
      },
    );
    await page.getByTestId(`share-stop-${shareId}`).click();
    await page.getByTestId(`share-stop-confirm-${shareId}`).click();
    await expect(page.getByTestId(`share-row-${shareId}`)).toHaveCount(0, {
      timeout: 15_000,
    });
    const { imageGenerationJob } = await gql<{
      imageGenerationJob: { state: string; reasonMessage: string | null };
    }>(
      player,
      `query ($id: UUID!) { imageGenerationJob(id: $id) { state reasonMessage } }`,
      { id: generateImage.id },
    );
    expect(imageGenerationJob).toEqual({
      state: "INTERRUPTED",
      reasonMessage:
        "Sharing of this generator stopped before it got to your picture.",
    });
  });

  await player.context().close();
});
