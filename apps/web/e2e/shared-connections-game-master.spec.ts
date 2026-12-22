import type { ChildProcess } from "node:child_process";
import { expect, test } from "./fixtures/test";
import { inviteAndJoinAsPlayer } from "./fixtures/helpers";
import {
  createKey,
  flagOnForSpec,
  startWorker,
  stopWorker,
  workerBinary,
  workerBuilt,
} from "./fixtures/localAi";
import { gql, refused, setTable, share } from "./fixtures/sharedConnections";

/**
 * Spec 125 US5: the Game Master's say.
 *
 * In W, player P shares their own generator. The Game Master stops P's
 * share from W's Connections page: P is told the Game Master stopped it.
 * P shares again; the Game Master switches sharing off for W: the share
 * ends, P is told, and P's share dialog says sharing is off there. A
 * player cannot reach the switch.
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

const NOTICES = `query { myNotices(limit: 20) { kind payload } }`;

async function stoppedNotices(
  page: Parameters<typeof gql>[0],
  reason: string,
): Promise<number> {
  const { myNotices } = await gql<{
    myNotices: { kind: string; payload: { reason?: string } | null }[];
  }>(page, NOTICES);
  return myNotices.filter(
    (n) => n.kind === "share_stopped" && n.payload?.reason === reason,
  ).length;
}

test("the Game Master stops a member's share and switches sharing off", async ({
  page,
  browser,
  baseURL,
}) => {
  test.setTimeout(240_000);
  // The Game Master's own worker stays off; the table only needs the world.
  const table = await setTable(page, browser, baseURL!, "Game Master Table");
  await stopWorker(table.worker);
  const { worldId, worldName } = table;

  // P, a second player, pairs a worker of their own and shares it.
  const sharer = await inviteAndJoinAsPlayer(browser, page, worldId, "e2eshp");
  const secret = await createKey(sharer, "e2e member desktop");
  worker = startWorker(baseURL!, secret);
  const { myLocalAiKeys } = await gql<{
    myLocalAiKeys: { id: string; name: string }[];
  }>(sharer, `query { myLocalAiKeys { id name } }`);
  const keyId = myLocalAiKeys.find((k) => k.name === "e2e member desktop")!.id;
  const first = await share(sharer, keyId, worldId);

  await test.step("the Game Master stops P's share; P is told", async () => {
    await page.goto(`/world/${worldId}/settings/connections`);
    await page.getByTestId(`world-share-stop-${first}`).click();
    await page.getByTestId(`world-share-stop-confirm-${first}`).click();
    await expect(page.getByTestId(`world-share-${first}`)).toHaveCount(0, {
      timeout: 15_000,
    });
    await expect
      .poll(() => stoppedNotices(sharer, "stopped_by_gm"), { timeout: 15_000 })
      .toBe(1);
  });

  await test.step("a player cannot reach the switch", async () => {
    await table.player.goto(`/world/${worldId}/settings/connections`);
    await expect(
      table.player.getByTestId("world-connections-member-page"),
    ).toBeVisible({ timeout: 15_000 });
    await expect(
      table.player.getByTestId("world-connection-sharing-switch"),
    ).toHaveCount(0);
    const answer = await refused(
      table.player,
      `mutation ($worldId: UUID!) {
        setWorldConnectionSharing(worldId: $worldId, allowed: false) { allowed }
      }`,
      { worldId },
    );
    expect(answer.code).toBe("FORBIDDEN");
  });

  const second = await share(sharer, keyId, worldId);

  await test.step("the Game Master switches sharing off; the share ends and P is told", async () => {
    await page.reload();
    const toggle = page.getByTestId("world-connection-sharing-switch");
    await expect(toggle).toBeChecked({ timeout: 15_000 });
    // The switch is the server's state: it flips once the server answers.
    await toggle.click();
    await expect(toggle).not.toBeChecked({ timeout: 15_000 });
    await expect(page.getByTestId("world-shares-none")).toContainText(
      "switched off",
      { timeout: 15_000 },
    );
    await expect(page.getByTestId(`world-share-${second}`)).toHaveCount(0);
    await expect
      .poll(() => stoppedNotices(sharer, "sharing_turned_off"), {
        timeout: 15_000,
      })
      .toBe(1);
  });

  await test.step("P's share dialog says sharing is off there", async () => {
    await sharer.goto("/settings/connections#local-ai");
    await sharer.getByTestId(`share-connection-${keyId}`).click();
    const dialog = sharer.getByTestId("share-connection-dialog");
    await expect(dialog).toBeVisible();
    await expect(dialog.getByTestId("share-connection-world")).toContainText(
      `${worldName} — The Game Master turned sharing off here`,
    );
    await expect(
      dialog.getByTestId("share-connection-worlds-off"),
    ).toBeVisible();
  });

  await test.step("the Game Master turns sharing back on; P can share again", async () => {
    const toggle = page.getByTestId("world-connection-sharing-switch");
    await toggle.click();
    await expect(toggle).toBeChecked({ timeout: 15_000 });
    const third = await share(sharer, keyId, worldId);
    await page.reload();
    await expect(page.getByTestId(`world-share-${third}`)).toBeVisible({
      timeout: 15_000,
    });
  });

  await table.player.context().close();
  await sharer.context().close();
});
