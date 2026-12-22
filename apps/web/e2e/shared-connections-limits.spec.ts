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
 * request is refused, saying when it resets, and the Generate dialog shows
 * the limit on the choice; B asking for a lore entry's cover is refused,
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
  const { player, worldId, actorId, sharerName } = table;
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

    const again = await openPortraitGenerate(player, worldId, actorId);
    await expect(again.getByTestId("generator-choice")).toContainText(
      /Limit reached, resets at \d\d:\d\d/,
      { timeout: 15_000 },
    );
    const answer = await refused(player, GENERATE, {
      input: {
        target: { kind: "ACTOR", id: actorId, role: "portrait" },
        prompt: "a second lantern bearer",
        shareId,
      },
    });
    expect(answer.code).toBe("SHARE_DAILY_CAP");
    await player.keyboard.press("Escape");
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
          level: "Editor",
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
    const dialog = await openPortraitGenerate(player, worldId, actorId);
    await expect(dialog.getByTestId("generator-choice")).toContainText(
      "Paused",
    );
    await player.keyboard.press("Escape");

    await page.getByTestId(`share-pause-${shareId}`).click();
    await expect(page.getByTestId(`share-pause-${shareId}`)).toHaveText(
      "Pause",
    );
  });

  await test.step("US4: stopped with B's request queued, B is told", async () => {
    // A's generator goes quiet, so B's request waits in the queue.
    await stopWorker(worker);
    worker = null;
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

  void sharerName;
  await player.context().close();
});
