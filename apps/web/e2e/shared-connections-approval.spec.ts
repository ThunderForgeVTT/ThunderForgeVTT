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
  openPortraitGenerate,
  setTable,
  share,
} from "./fixtures/sharedConnections";

/**
 * Spec 125 US2: the sharer approves requests.
 *
 * A switches W's share to "Wait for my approval" from the share's Edit. B
 * asks and is told it waits for A. A has a notice, and the request with B's
 * description under "Waiting for you"; A declines it with a reason, and B
 * sees the reason. B asks again; A approves; it is made and B uses it.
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

test("a request through a share waits for the sharer, who declines or approves it", async ({
  page,
  browser,
  baseURL,
}) => {
  test.setTimeout(240_000);
  const table = await setTable(page, browser, baseURL!, "Approval Table");
  worker = table.worker;
  const { player, worldId, actorId, sharerName, askerName } = table;
  const shareId = await share(page, table.keyId, worldId);

  await test.step("A switches the share to wait for approval", async () => {
    await page.goto("/settings/connections#local-ai");
    await page.getByTestId(`share-edit-${shareId}`).click();
    const dialog = page.getByTestId("share-connection-dialog");
    await expect(dialog).toBeVisible();
    await dialog.getByLabel("Wait for my approval").check();
    await dialog.getByTestId("share-connection-submit").click();
    await expect(dialog).toBeHidden();
    await expect(page.getByTestId(`share-row-${shareId}`)).toContainText(
      "Waits for your approval",
    );
  });

  const first = "a halfling sheltering from the rain";

  await test.step("B asks, and is told it waits for A", async () => {
    const dialog = await openPortraitGenerate(player, worldId, actorId);
    await expect(dialog).toContainText(`${sharerName} approves each request.`);
    await dialog.getByTestId("generate-image-prompt").fill(first);
    await dialog.getByTestId("generate-image-submit").click();
    await expect(dialog.getByTestId("generate-image-working")).toContainText(
      `Waiting for ${sharerName} to approve`,
      { timeout: 15_000 },
    );
  });

  await test.step("A is told, sees the description, and declines with a reason", async () => {
    const { myNotices } = await gql<{
      myNotices: { kind: string; payload: { askerName?: string } | null }[];
    }>(page, `query { myNotices(limit: 20) { kind payload } }`);
    expect(
      myNotices.some(
        (n) =>
          n.kind === "shared_request_waiting" &&
          n.payload?.askerName === askerName,
      ),
    ).toBe(true);
    await page.goto("/settings/connections");
    const waiting = page.getByTestId("shared-requests-waiting");
    await expect(waiting).toBeVisible({ timeout: 20_000 });
    const request = waiting.locator('[data-testid^="shared-request-"]').first();
    await expect(request).toContainText(askerName);
    await expect(request).toContainText(first);
    await request.getByRole("button", { name: "Decline…" }).click();
    await request
      .getByLabel("Reason (optional, they see it)")
      .fill("Not tonight, the table is full");
    await request.getByRole("button", { name: "Decline", exact: true }).click();
    await expect(waiting).toBeHidden({ timeout: 15_000 });
  });

  await test.step("B sees the reason", async () => {
    const dialog = player.getByTestId("generate-image-dialog");
    await expect(dialog.getByTestId("generate-image-ended")).toContainText(
      `${sharerName} declined: Not tonight, the table is full`,
      { timeout: 20_000 },
    );
  });

  await test.step("B asks again; A approves; B uses the picture", async () => {
    const dialog = await openPortraitGenerate(player, worldId, actorId);
    await dialog
      .getByTestId("generate-image-prompt")
      .fill("a halfling under a bright sky");
    await dialog.getByTestId("generate-image-submit").click();
    await expect(dialog.getByTestId("generate-image-working")).toContainText(
      `Waiting for ${sharerName} to approve`,
      { timeout: 15_000 },
    );
    await page.goto("/settings/connections");
    const waiting = page.getByTestId("shared-requests-waiting");
    await expect(waiting).toBeVisible({ timeout: 20_000 });
    await waiting.getByRole("button", { name: "Approve" }).first().click();
    await expect(waiting).toBeHidden({ timeout: 15_000 });
    await expect(dialog.getByTestId("generate-image-candidate")).toBeVisible({
      timeout: 40_000,
    });
    await dialog.getByTestId("generate-image-accept").click();
    await expect(dialog).toBeHidden();
  });

  await player.context().close();
});
