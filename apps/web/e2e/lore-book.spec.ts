import { test, expect, type Page } from "./fixtures/test";
import {
  graphql,
  inviteAndJoinAsPlayer,
  registerAndCreateWorld,
} from "./fixtures/helpers";

/**
 * Spec 108 US1: an entry opens like the page of a book. A cover with a
 * focal point every crop keeps, a lead image the opening wraps around, a
 * drop cap, an in-world notice shown on its own, thumbnails wherever the
 * entry is listed, and a secret block no player ever sees.
 */

const SECRET_WORD = "Quillfeather";

/** A real raster image: the upload route transcodes, so SVG will not do. */
async function picture(page: Page, name: string) {
  const buffer = await page.screenshot({
    clip: { x: 0, y: 0, width: 600, height: 300 },
  });
  return { name, mimeType: "image/png", buffer };
}

async function createEntry(
  page: Page,
  worldId: string,
  title: string,
  content: string,
): Promise<string> {
  const created = await graphql<{
    data?: { createLoreEntry?: { id: string } };
    errors?: { message: string }[];
  }>(
    page,
    `
      mutation ($input: CreateLoreEntryInput!) {
        createLoreEntry(input: $input) {
          id
        }
      }
    `,
    { input: { worldId, title, content } },
  );
  const id = created.data?.createLoreEntry?.id;
  if (!id) throw new Error(JSON.stringify(created.errors ?? created));
  return id;
}

/** The focal point is set by a click, so it lands within a point of where
 * it was aimed, depending on the box's size. */
async function expectFocalNear(page: Page, x: number, y: number) {
  await expect
    .poll(async () => {
      const at = await page
        .getByTestId("lore-cover-image")
        .evaluate((img) => getComputedStyle(img).objectPosition);
      const [ax, ay] = at.split(" ").map((v) => parseFloat(v));
      return Math.abs(ax - x) <= 1 && Math.abs(ay - y) <= 1 ? "near" : at;
    })
    .toBe("near");
}

test.describe("Spec 108 US1: the book look", () => {
  test("a cover, a lead image, a drop cap and a notice, for the Game Master and a player", async ({
    page,
    browser,
  }) => {
    const worldId = await registerAndCreateWorld(page, "Book Look", "e2ebook");
    const entryId = await createEntry(
      page,
      worldId,
      "The Cracked Cauldron",
      [
        "A crooked tavern under a crooked sign, where apprentices drink on credit.",
        "",
        "## The Cellar",
        "",
        "Nobody goes down there.",
        "",
        ":::notice",
        "**Credit stopped.**",
        "",
        "By order of Mother Hesk.",
        ":::",
        "",
        ":::secret",
        `The familiar is called ${SECRET_WORD}.`,
        ":::",
      ].join("\n"),
    );

    await page.goto(`/world/${worldId}/lore/${entryId}/edit`);
    const editor = page.getByTestId("lore-imagery-editor");
    await expect(editor).toBeVisible({ timeout: 15_000 });

    await editor
      .getByTestId("lore-cover-upload")
      .setInputFiles(await picture(page, "cover.png"));
    const focal = editor.getByTestId("lore-cover-focal");
    await expect(focal).toBeVisible({ timeout: 15_000 });

    // The focal point is where the Game Master clicks.
    const box = (await focal.boundingBox())!;
    await focal.click({
      position: { x: box.width * 0.8, y: box.height * 0.3 },
    });
    await expect
      .poll(async () => {
        const read = await graphql<{
          data?: { loreEntry?: { cover?: { focalX: number; focalY: number } } };
        }>(
          page,
          `
            query ($w: UUID!, $s: String!) {
              loreEntry(worldId: $w, slug: $s) {
                cover {
                  focalX
                  focalY
                }
              }
            }
          `,
          { w: worldId, s: entryId },
        );
        const c = read.data?.loreEntry?.cover;
        return c
          ? [Math.round(c.focalX * 10), Math.round(c.focalY * 10)]
          : null;
      })
      .toEqual([8, 3]);

    await editor
      .getByTestId("lore-lead-upload")
      .setInputFiles(await picture(page, "hesk.png"));
    const caption = editor.getByTestId("lore-lead-caption");
    await expect(caption).toBeVisible({ timeout: 15_000 });
    await caption.fill("Mother Hesk, drawn by Pell");
    await caption.blur();
    await editor.getByTestId("lore-drop-cap").click();
    await expect(editor.getByTestId("lore-drop-cap")).toHaveAttribute(
      "data-state",
      "checked",
    );

    // The Game Master reads it: cover, lead image with caption, drop cap,
    // the notice set apart, and the secret marked as theirs.
    await page.goto(`/world/${worldId}/lore/${entryId}/view`);
    await expect(page.getByTestId("lore-cover")).toBeVisible();
    await expectFocalNear(page, 80, 30);
    await expect(page.getByTestId("lore-lead")).toContainText(
      "Mother Hesk, drawn by Pell",
    );
    const prose = page.getByTestId("lore-markdown-rendered");
    await expect(prose).toHaveClass(/lore-drop-cap/);
    await expect(prose.locator("aside.lore-doc-notice")).toContainText(
      "Credit stopped.",
    );
    await expect(prose.locator(".lore-secret")).toContainText(SECRET_WORD);

    // A notice opens on its own, to hand to the table.
    await prose.locator("aside.lore-doc-notice").click();
    await expect(page.getByTestId("lore-document-view")).toContainText(
      "By order of Mother Hesk.",
    );
    await page.keyboard.press("Escape");

    // The cover is the entry's thumbnail wherever it is listed.
    await page.goto(`/world/${worldId}/lore`);
    await expect(page.getByTestId("lore-thumb").first()).toBeVisible({
      timeout: 15_000,
    });

    // A phone keeps the focal point in the crop: the same position, a
    // narrower box.
    await page.setViewportSize({ width: 375, height: 800 });
    await page.goto(`/world/${worldId}/lore/${entryId}/view`);
    await expectFocalNear(page, 80, 30);
    // Above the paragraph on a phone, never squeezing it into a sliver.
    await expect(page.getByTestId("lore-lead")).toHaveCSS("float", "none");

    // A player sees the same look, the notice, and not one word of the
    // secret, on the page or in search.
    const player = await inviteAndJoinAsPlayer(browser, page, worldId);
    await player.goto(`/world/${worldId}/lore/${entryId}/view`);
    await expect(player.getByTestId("lore-cover")).toBeVisible({
      timeout: 15_000,
    });
    await expect(player.getByTestId("lore-lead")).toBeVisible();
    const playerProse = player.getByTestId("lore-markdown-rendered");
    await expect(playerProse.locator("aside.lore-doc-notice")).toBeVisible();
    await expect(playerProse).not.toContainText(SECRET_WORD);
    await expect(playerProse.locator(".lore-secret")).toHaveCount(0);
    const found = await graphql<{
      data?: { searchLore?: unknown[]; loreEntry?: { content: string } };
    }>(
      player,
      `
        query ($w: UUID!, $q: String!, $s: String!) {
          searchLore(worldId: $w, query: $q) {
            excerpt
          }
          loreEntry(worldId: $w, slug: $s) {
            content
          }
        }
      `,
      { w: worldId, q: SECRET_WORD, s: entryId },
    );
    expect(found.data?.searchLore).toEqual([]);
    expect(found.data?.loreEntry?.content).not.toContain(SECRET_WORD);
    await player.context().close();
  });
});
