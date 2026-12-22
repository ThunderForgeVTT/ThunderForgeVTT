import type { ChildProcess } from "node:child_process";
import { expect, test, type Page } from "./fixtures/test";
import {
  graphql,
  inviteAndJoinAsPlayer,
  registerAndCreateWorld,
} from "./fixtures/helpers";
import {
  createKey,
  flagOnForSpec,
  startWorker,
  stopWorker,
  workerBuilt,
  workerBinary,
} from "./fixtures/localAi";

/**
 * Spec 125 US1: a Game Master shares their generator with their game.
 *
 * A pairs the debug worker and shares it with W from Connections → Local AI
 * suites, run at once. B, a player of W with no generator of their own,
 * opens their character's portrait → Generate: the dialog offers A's
 * generator, says the description goes to A's computer (OD1), and B
 * generates and uses the picture. A's share lists the request with no
 * description and no picture; the picture's record names B and that A
 * shared the generator; W's Connections page shows B the share.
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

type Answer<T> = { data?: T; errors?: { message: string }[] };

async function gql<T>(
  page: Page,
  query: string,
  variables: Record<string, unknown> = {},
): Promise<T> {
  const res = await graphql<Answer<T>>(page, query, variables);
  if (res.errors?.length || !res.data) {
    throw new Error(`GraphQL failed: ${JSON.stringify(res.errors ?? res)}`);
  }
  return res.data;
}

/** The name a person's pictures are recorded under (their username here). */
async function nameOf(page: Page): Promise<string> {
  const { me } = await gql<{ me: { username: string } }>(
    page,
    `query { me { username } }`,
  );
  return me.username;
}

test("a shared generator makes a player's portrait, and only the player uses it", async ({
  page,
  browser,
  baseURL,
}) => {
  test.setTimeout(180_000);
  const worldName = `Shared Table ${Date.now().toString(36)}`;
  const worldId = await registerAndCreateWorld(page, worldName);
  const sharerName = await nameOf(page);

  // A's character for B, offered for claiming.
  const { createActor } = await gql<{ createActor: { id: string } }>(
    page,
    `mutation ($input: CreateActorInput!) { createActor(input: $input) { id } }`,
    { input: { worldId, label: "Bryn Hollow", isNpc: false } },
  );
  const actorId = createActor.id;
  await gql(
    page,
    `mutation ($actorId: UUID!) {
      setActorAvailability(actorId: $actorId, available: true) { id }
    }`,
    { actorId },
  );

  // A pairs the debug worker.
  const secret = await createKey(page, "e2e shared desktop");
  worker = startWorker(baseURL!, secret);
  const { myLocalAiKeys } = await gql<{
    myLocalAiKeys: { id: string; name: string }[];
  }>(page, `query { myLocalAiKeys { id name } }`);
  const keyId = myLocalAiKeys.find((k) => k.name === "e2e shared desktop")!.id;

  // B joins W and claims the character; B has no generator.
  const player = await inviteAndJoinAsPlayer(browser, page, worldId, "e2eshb");
  const askerName = await nameOf(player);
  await gql(
    player,
    `mutation ($worldId: UUID!, $actorId: UUID!) {
      claimActor(worldId: $worldId, actorId: $actorId) { actorId }
    }`,
    { worldId, actorId },
  );

  await test.step("A shares the generator with W, run at once", async () => {
    await page.goto("/settings/connections#local-ai");
    const share = page.getByTestId(`share-connection-${keyId}`);
    await expect(share).toBeVisible({ timeout: 30_000 });
    await share.click();
    const dialog = page.getByTestId("share-connection-dialog");
    await expect(dialog).toBeVisible();
    await dialog
      .getByLabel("World", { exact: true })
      .selectOption({ label: worldName });
    await dialog.getByLabel("Run at once").check();
    // The defaults: no cap, own characters only, A's pictures first.
    await expect(
      dialog.getByLabel("Their own characters' portraits and tokens"),
    ).toBeChecked();
    await expect(dialog.getByLabel("My own pictures go first")).toBeChecked();
    await dialog.getByRole("button", { name: "Share", exact: true }).click();
    await expect(dialog).toBeHidden();
    const row = page.locator('[data-testid^="share-row-"]');
    await expect(row).toHaveCount(1);
    await expect(row).toContainText(worldName);
  });

  const prompt = "a freckled halfling with a lantern";

  await test.step("B asks A's generator for a portrait and uses it", async () => {
    await player.goto(`/world/${worldId}/actor/${actorId}/edit`);
    await expect(player.getByTestId("actor-imagery-panel")).toBeVisible();
    const generate = player.getByTestId("generate-image-actor-portrait");
    await expect(generate).toBeEnabled({ timeout: 30_000 });
    await generate.click();
    const dialog = player.getByTestId("generate-image-dialog");
    await expect(dialog).toBeVisible();
    const choice = dialog.getByTestId("generator-choice");
    await expect(choice).toContainText(`${sharerName}'s generator`);
    await expect(choice).toContainText("Online");
    await expect(
      dialog.getByText(
        `Made on ${sharerName}'s computer, which receives your description to draw it.`,
        { exact: true },
      ),
    ).toBeVisible();
    await dialog.getByTestId("generate-image-prompt").fill(prompt);
    await dialog.getByTestId("generate-image-submit").click();
    await expect(dialog.getByTestId("generate-image-candidate")).toBeVisible({
      timeout: 30_000,
    });
    await dialog.getByTestId("generate-image-accept").click();
    await expect(dialog).toBeHidden();
    await expect(
      player.getByTestId("actor-imagery-preview-portrait"),
    ).toBeVisible({ timeout: 15_000 });
  });

  await test.step("A's share lists the request, without its description or picture", async () => {
    await page.goto("/settings/connections#local-ai");
    const row = page.locator('[data-testid^="share-row-"]');
    await expect(row).toContainText(askerName, { timeout: 15_000 });
    await expect(row).not.toContainText(prompt);
    await expect(row.locator("img")).toHaveCount(0);
    // Through the API too: no prompt, no candidate is offered to A.
    const { myConnectionShares } = await gql<{
      myConnectionShares: {
        recentRequests: { askerName: string; state: string }[];
      }[];
    }>(
      page,
      `query { myConnectionShares { recentRequests { askerName state } } }`,
    );
    expect(myConnectionShares[0].recentRequests).toEqual([
      { askerName, state: "ACCEPTED" },
    ]);
  });

  await test.step("the picture's record names B, and that A shared the generator", async () => {
    const { actorImages } = await gql<{
      actorImages: {
        role: string;
        generation: { requestedByName: string; sharedBy: string | null } | null;
      }[];
    }>(
      player,
      `query ($actorId: UUID!) {
        actorImages(actorId: $actorId) {
          role
          generation { requestedByName sharedBy }
        }
      }`,
      { actorId },
    );
    expect(actorImages.find((i) => i.role === "portrait")?.generation).toEqual({
      requestedByName: askerName,
      sharedBy: sharerName,
    });
  });

  await test.step("W's Connections page shows B the shared generator", async () => {
    await player.goto(`/world/${worldId}/settings/connections`);
    const card = player.getByTestId("world-connections-shared-generators");
    await expect(card).toBeVisible({ timeout: 15_000 });
    const share = card.locator('[data-testid^="world-share-"]');
    await expect(share).toHaveCount(1);
    await expect(share).toContainText(sharerName);
    await expect(share).toContainText("Online");
  });

  await player.context().close();
});
