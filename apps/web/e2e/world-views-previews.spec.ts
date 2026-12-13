import type { Browser, Page } from "@playwright/test";
import { test, expect } from "./fixtures/test";
import {
  graphql,
  inviteAndJoinAsPlayer,
  registerAndCreateWorld,
  uniqueSuffix,
} from "./fixtures/helpers";

/**
 * Spec 105 (specs/105-world-shell-and-views), User Story 7 scenarios 5–6,
 * FR-034 to FR-036: a world's images are its members', and a link card may
 * show only the icon and header, only while the Game Master has previews
 * on.
 *
 * What a chat service would fetch is proved here through the whole stack
 * (the proxy, the session-less route, the store). The card's HTML, and the
 * `noindex` on every world page, come from the server's own `/world/*`
 * route, which only exists where the server serves a built client; the
 * e2e stack's client is vite's, so those are proved by the route's tests in
 * `static_files/world_preview_tests.rs`.
 */

function picture(name: string) {
  return {
    name: `${name}.svg`,
    mimeType: "image/svg+xml",
    buffer: Buffer.from(
      `<svg xmlns="http://www.w3.org/2000/svg" width="400" height="200"><rect width="100%" height="100%" fill="#336"/></svg>`,
    ),
  };
}

type Images = Record<
  "icon" | "header" | "background" | "map",
  { url: string; thumbUrl: string } | null
>;

async function imagesOf(page: Page, worldId: string): Promise<Images> {
  const result = await graphql<{
    data?: { world: { linkPreviews: boolean; images: Images } };
  }>(
    page,
    `
      query ($id: UUID!) {
        world(id: $id) {
          linkPreviews
          images {
            icon {
              url
              thumbUrl
            }
            header {
              url
              thumbUrl
            }
            background {
              url
              thumbUrl
            }
            map {
              url
              thumbUrl
            }
          }
        }
      }
    `,
    { id: worldId },
  );
  return result.data!.world.images;
}

/** The status a caller gets for each image, full size and thumbnail. */
async function statuses(
  fetchAs: (url: string) => Promise<number>,
  images: Images,
): Promise<Record<string, [number, number]>> {
  const out: Record<string, [number, number]> = {};
  for (const [role, image] of Object.entries(images)) {
    if (!image) continue;
    out[role] = [await fetchAs(image.url), await fetchAs(image.thumbUrl)];
  }
  return out;
}

async function stranger(browser: Browser, origin: string) {
  // A context with no session: what a chat service's crawler is.
  const context = await browser.newContext({ baseURL: origin });
  return {
    get: async (url: string) => (await context.request.get(url)).status(),
    close: () => context.close(),
  };
}

test.describe("world views: link previews", () => {
  test("a stranger sees the icon and header only while previews are on", async ({
    page,
    browser,
  }) => {
    test.setTimeout(120_000);
    const worldId = await registerAndCreateWorld(
      page,
      `E2E Previews ${uniqueSuffix()}`,
      "e2eprev",
    );
    const player = await inviteAndJoinAsPlayer(browser, page, worldId);

    await page.goto(`/world/${worldId}/settings/system`);
    const card = page.getByTestId("world-look-card");
    await expect(card).toBeVisible({ timeout: 15_000 });
    for (const role of ["icon", "header", "background", "map"]) {
      await card
        .getByLabel(`Set the world's ${role}`)
        .setInputFiles(picture(role));
      await expect(card.getByTestId(`world-look-preview-${role}`)).toBeVisible({
        timeout: 15_000,
      });
    }
    const images = await imagesOf(page, worldId);
    const origin = new URL(page.url()).origin;
    const outsider = await stranger(browser, origin);
    const asPlayer = async (url: string) =>
      (await player.request.get(url)).status();

    // Scenario 6, FR-034: off by default, a stranger gets nothing at all.
    const switchOff = card.getByTestId("world-look-link-previews");
    await expect(switchOff).not.toBeChecked();
    expect(await statuses(outsider.get, images)).toEqual({
      icon: [404, 404],
      header: [404, 404],
      background: [404, 404],
      map: [404, 404],
    });
    // A member gets every one.
    expect(await statuses(asPlayer, images)).toEqual({
      icon: [200, 200],
      header: [200, 200],
      background: [200, 200],
      map: [200, 200],
    });

    // Scenario 5, FR-035: on, the card's two images and nothing else.
    await switchOff.click();
    await expect(switchOff).toBeChecked();
    expect(await statuses(outsider.get, images)).toEqual({
      icon: [200, 200],
      header: [200, 200],
      background: [404, 404],
      map: [404, 404],
    });

    // Off again closes them.
    await switchOff.click();
    await expect(switchOff).not.toBeChecked();
    expect((await statuses(outsider.get, images)).header).toEqual([404, 404]);

    // The switch is the Game Master's: a player's attempt is refused.
    const refused = await graphql<{ errors?: unknown[] }>(
      player,
      `
        mutation ($w: UUID!) {
          setWorldLinkPreviews(worldId: $w, enabled: true) {
            id
          }
        }
      `,
      { w: worldId },
    );
    expect(refused.errors?.length ?? 0).toBeGreaterThan(0);
    expect((await statuses(outsider.get, images)).icon).toEqual([404, 404]);

    await outsider.close();
  });
});
