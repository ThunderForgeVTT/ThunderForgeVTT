import { test, expect, type APIResponse, type Page } from "./fixtures/test";
import {
  graphql,
  registerAndCreateWorld,
  uniqueSuffix,
} from "./fixtures/helpers";
import {
  createToken,
  createWorldAndPlay,
  register,
  tokenPosition,
  waitForEngineReady,
  waitForTokenTrafficToSettle,
} from "./fixtures/offline";

/**
 * specs/127-server-resilience (quickstart §4): hostile requests are refused
 * with their contract shape (contracts/refusals.md), against the real stack,
 * as a signed-out caller on `/api/graphql/public` and as a signed-in person
 * on `/api/graphql`; an upload under its 50 MiB cap still gets through the
 * body caps; and the server still answers an ordinary request afterwards.
 *
 * The panic and lifecycle claims need a release build and are proven by
 * `pnpm resilience:probe`, not here.
 */

const MIB = 1024 * 1024;

/** The budget's name as the refusal's sentence says it (refusal.rs). */
const NOUN: Record<string, string> = {
  literal_nesting: "literal nesting",
  aliases: "alias",
  fields: "field",
};

/** `{ a { a { ... { a } } } }` with the deepest field at `depth`. */
function deepQuery(depth: number): string {
  return `{ ${"a { ".repeat(depth - 1)}a${" }".repeat(depth - 1)} }`;
}

function aliasQuery(count: number): string {
  const fields = Array.from({ length: count }, (_, i) => `a${i}: __typename`);
  return `{ ${fields.join(" ")} }`;
}

/** A literal nested `depth` deep in an argument. */
function deepLiteralQuery(depth: number): string {
  return `{ sharedCollection(token: ${"[".repeat(depth)}1${"]".repeat(depth)}) { __typename } }`;
}

interface Refused {
  errors?: Array<{
    message: string;
    extensions?: { code?: string; budget?: string; limit?: number };
  }>;
}

async function csrfHeader(page: Page): Promise<Record<string, string>> {
  const token = (await page.context().cookies()).find(
    (cookie) => cookie.name === "csrf_token",
  )?.value;
  return token ? { "x-csrf-token": token } : {};
}

async function postJson(
  page: Page,
  path: string,
  body: string,
): Promise<APIResponse> {
  return page.request.post(path, {
    headers: {
      "Content-Type": "application/json",
      ...(await csrfHeader(page)),
    },
    data: body,
  });
}

async function expectBudget(
  page: Page,
  path: string,
  query: string,
  budget: string,
  limit: number,
): Promise<void> {
  const response = await postJson(page, path, JSON.stringify({ query }));
  expect(response.status(), `${budget} on ${path}`).toBe(200);
  const body = (await response.json()) as Refused;
  expect(body.errors?.[0]?.extensions).toEqual({
    code: "BUDGET_EXCEEDED",
    budget,
    limit,
  });
  expect(body.errors?.[0]?.message).toBe(
    `The query exceeds the ${NOUN[budget] ?? budget} budget (${limit}).`,
  );
}

async function expectBodyRefused(page: Page, path: string): Promise<void> {
  const padding = "x".repeat(2 * MIB);
  const response = await postJson(
    page,
    path,
    JSON.stringify({ query: "{ __typename }", variables: { padding } }),
  );
  expect(response.status(), `2 MiB on ${path}`).toBe(413);
  expect(await response.json()).toEqual({ error: "body_size", limit: MIB });
}

test.describe("spec 127: hostile requests are refused, the server stays up", () => {
  test("a signed-out caller meets the anonymous budgets", async ({ page }) => {
    await page.goto("/");
    const path = "/api/graphql/public";
    await expectBudget(page, path, deepQuery(9), "depth", 8);
    await expectBudget(page, path, aliasQuery(11), "aliases", 10);
    await expectBudget(
      page,
      path,
      deepLiteralQuery(5000),
      "literal_nesting",
      16,
    );
    await expectBodyRefused(page, path);

    // Still answering.
    const ready = await page.request.get("/api/readyz");
    expect(ready.status()).toBe(200);
  });

  test("a signed-in person meets the signed-in budgets, and uploads still fit", async ({
    page,
  }) => {
    const worldId = await registerAndCreateWorld(
      page,
      `E2E Resilience ${uniqueSuffix()}`,
      "e2eresil",
    );
    const path = "/api/graphql";
    await expectBudget(page, path, deepQuery(17), "depth", 16);
    await expectBudget(page, path, aliasQuery(51), "aliases", 50);
    await expectBudget(
      page,
      path,
      deepLiteralQuery(5000),
      "literal_nesting",
      32,
    );
    await expectBodyRefused(page, path);

    // A 40 MiB map file passes the body caps: whatever the importer makes
    // of the bytes, the answer is not a body-size refusal.
    const scenes = await graphql<{
      data?: { scenes: Array<{ sceneId: string }> };
    }>(
      page,
      `
        query ($worldId: UUID!) {
          scenes(worldId: $worldId) {
            sceneId
          }
        }
      `,
      {
        worldId,
      },
    );
    const sceneId = scenes.data?.scenes[0]?.sceneId;
    expect(sceneId, "the world's starting scene").toBeTruthy();
    const upload = await page.request.post(
      `/api/scenes/${sceneId}/import/uvtt`,
      {
        headers: await csrfHeader(page),
        multipart: {
          file: {
            name: "big.dd2vtt",
            mimeType: "application/json",
            buffer: Buffer.alloc(40 * MIB, 0x20),
          },
        },
        timeout: 120_000,
      },
    );
    expect(upload.status(), await upload.text()).not.toBe(413);

    // And an ordinary query still answers, as this person.
    const ordinary = await graphql<{ data?: { __typename: string } }>(
      page,
      "{ __typename }",
      {},
    );
    expect(ordinary.data?.__typename).toBeTruthy();
  });
  test("a second page keeps receiving a token move through the hostile requests", async ({
    page,
  }) => {
    test.setTimeout(4 * 60_000);
    await register(page, "resil");
    await createWorldAndPlay(page, `E2E Resilience Sync ${uniqueSuffix()}`);
    await waitForEngineReady(page);
    const tokenId = await createToken(page);
    await waitForTokenTrafficToSettle(page);

    const second = await page.context().newPage();
    await second.goto(page.url());
    await waitForEngineReady(second);
    await expect
      .poll(() => tokenPosition(second, tokenId), { timeout: 20_000 })
      .not.toBeNull();

    // The hostile requests, from the first page, while the second watches.
    const path = "/api/graphql";
    await expectBudget(page, path, deepQuery(17), "depth", 16);
    await expectBudget(page, path, aliasQuery(51), "aliases", 50);
    await expectBudget(
      page,
      path,
      deepLiteralQuery(5000),
      "literal_nesting",
      32,
    );
    await expectBodyRefused(page, path);

    // A move after them still reaches the second page over its socket.
    const before = await tokenPosition(second, tokenId);
    const to = { x: (before?.x ?? 0) + 210, y: (before?.y ?? 0) + 140 };
    await graphql(
      page,
      `
        mutation ($tokenId: UUID!, $input: GraphQLUpdateTokenInput!) {
          updateToken(tokenId: $tokenId, input: $input) {
            tokenId
          }
        }
      `,
      { tokenId, input: to },
    );
    await expect
      .poll(() => tokenPosition(second, tokenId), { timeout: 20_000 })
      .toMatchObject(to);
    await second.close();
  });
});
