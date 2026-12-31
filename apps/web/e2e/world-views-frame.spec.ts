import type { Page } from "@playwright/test";
import { test, expect } from "./fixtures/test";
import {
  graphql,
  registerAndCreateWorld,
  uniqueSuffix,
} from "./fixtures/helpers";

/**
 * Spec 105 (specs/105-world-shell-and-views), User Story 1: the world stays
 * around you. One frame (heading, Play, navigation) around every page of a
 * world; it stays mounted from the home to a lore entry, an actor and an
 * item, marks the area each page belongs to, and Back to the home returns to
 * the place the reader left.
 */

type Gql<T> = { data?: T; errors?: unknown[] };

async function create<T>(
  page: Page,
  query: string,
  input: Record<string, unknown>,
): Promise<T> {
  const result = await graphql<Gql<T>>(page, query, { input });
  expect(result.errors, JSON.stringify(result.errors)).toBeUndefined();
  return result.data as T;
}

/** A client-side route change, as a link would make: the document stays. */
async function spaGo(page: Page, path: string) {
  await page.evaluate((to) => {
    window.history.pushState({}, "", to);
    window.dispatchEvent(new PopStateEvent("popstate"));
  }, path);
  await page.waitForURL((url) => url.pathname === path.split("?")[0]);
}

const frameMount = (page: Page) =>
  page.getByTestId("world-section-shell").getAttribute("data-frame-mount");

const marked = (page: Page) =>
  page
    .getByTestId("world-sidebar-nav")
    .locator('[aria-current="page"]')
    .getAttribute("data-testid");

async function worldWithOneOfEach(page: Page) {
  const suffix = uniqueSuffix();
  const worldId = await registerAndCreateWorld(
    page,
    `E2E Frame ${suffix}`,
    "e2eframe",
  );
  const { createLoreEntry } = await create<{
    createLoreEntry: { id: string };
  }>(
    page,
    `mutation ($input: CreateLoreEntryInput!) { createLoreEntry(input: $input) { id } }`,
    { worldId, title: `The Old Road ${suffix}`, content: "It runs north." },
  );
  const { createActor } = await create<{ createActor: { id: string } }>(
    page,
    `mutation ($input: CreateActorInput!) { createActor(input: $input) { id } }`,
    { worldId, label: `Warden ${suffix}`, isNpc: true },
  );
  const { createItem } = await create<{ createItem: { id: string } }>(
    page,
    `mutation ($input: CreateItemInput!) { createItem(input: $input) { id } }`,
    { worldId, name: `Lantern ${suffix}`, description: null },
  );
  return {
    worldId,
    loreId: createLoreEntry.id,
    npcId: createActor.id,
    itemId: createItem.id,
  };
}

for (const viewport of [
  { name: "desktop", width: 1280, height: 900 },
  { name: "phone", width: 390, height: 844 },
]) {
  test.describe(`world views: frame (${viewport.name})`, () => {
    test.use({ viewport: { width: viewport.width, height: viewport.height } });

    test("the frame stays mounted and marks each page's area", async ({
      page,
    }) => {
      const { worldId, loreId, npcId, itemId } = await worldWithOneOfEach(page);
      const base = `/world/${worldId}`;
      await page.goto(base);
      await expect(page.getByTestId("world-sidebar-nav")).toBeVisible();
      const mount = await frameMount(page);
      expect(mount).toBeTruthy();

      await spaGo(page, `${base}/lore/${loreId}/view`);
      await expect.poll(() => marked(page)).toBe("world-nav-lore");

      await spaGo(page, `${base}/actor/${npcId}/view`);
      await expect(page.getByTestId("actor-view")).toBeVisible();
      await expect.poll(() => marked(page)).toBe("world-nav-actors");

      await spaGo(page, `${base}/item/${itemId}/view`);
      await expect.poll(() => marked(page)).toBe("world-nav-items");

      // One frame the whole way: its heading and nav were never redrawn.
      expect(await frameMount(page)).toBe(mount);
      await expect(page.getByTestId("play-button")).toBeVisible();

      // The world's name leads home, still in the same frame.
      await page.getByTestId("world-frame-home").click();
      await page.waitForURL((url) => url.pathname === base);
      expect(await frameMount(page)).toBe(mount);
    });

    test("Back to the home returns to where the reader was", async ({
      page,
    }) => {
      const { worldId, loreId } = await worldWithOneOfEach(page);
      const base = `/world/${worldId}`;
      await page.goto(base);
      await expect(page.getByTestId("stream-section-overview")).toBeVisible();

      // Well into the page, by hand, as a reader scrolls.
      await page.mouse.move(viewport.width / 2, viewport.height / 2);
      for (let i = 0; i < 6; i += 1) {
        await page.mouse.wheel(0, 400);
        await page.waitForTimeout(100);
      }
      // At rest: the stream remembers the place once scrolling stops.
      await page.waitForTimeout(600);
      const left = await page.evaluate(() => window.scrollY);
      expect(left).toBeGreaterThan(600);

      await spaGo(page, `${base}/lore/${loreId}/view`);
      await expect.poll(() => marked(page)).toBe("world-nav-lore");

      await page.goBack();
      await expect
        .poll(async () =>
          Math.abs((await page.evaluate(() => window.scrollY)) - left),
        )
        .toBeLessThanOrEqual(8);
    });
  });
}
