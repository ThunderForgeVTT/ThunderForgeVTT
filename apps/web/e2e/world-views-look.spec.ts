import type { Locator, Page } from "@playwright/test";
import { test, expect } from "./fixtures/test";
import {
  inviteAndJoinAsPlayer,
  registerAndCreateWorld,
  uniqueSuffix,
} from "./fixtures/helpers";

/**
 * Spec 105 (specs/105-world-shell-and-views), User Story 7: a world that
 * looks like itself. The Game Master sets an icon, a header, a background
 * and a map; every member sees them in the frame and on the lore page, the
 * map opens to zoom, a refused upload keeps what was there, and a world
 * without them looks as worlds always have.
 */

function picture(name: string, width: number, height: number, fill: string) {
  return {
    name: `${name}.svg`,
    mimeType: "image/svg+xml",
    buffer: Buffer.from(
      `<svg xmlns="http://www.w3.org/2000/svg" width="${width}" height="${height}">` +
        `<rect width="100%" height="100%" fill="${fill}"/>` +
        `<circle cx="50%" cy="50%" r="20%" fill="#f4e4c1"/></svg>`,
    ),
  };
}

/** Shown, and the image actually decoded: no broken pictures. */
async function expectDrawn(image: Locator) {
  await expect(image).toBeVisible({ timeout: 15_000 });
  await expect
    .poll(() => image.evaluate((el: HTMLImageElement) => el.naturalWidth), {
      timeout: 15_000,
    })
    .toBeGreaterThan(0);
}

async function expectPlain(page: Page, worldId: string) {
  await page.goto(`/world/${worldId}`);
  await expect(page.getByTestId("world-frame-home")).toBeVisible({
    timeout: 15_000,
  });
  await expect(page.getByTestId("world-frame-banner")).toHaveCount(0);
  await expect(page.getByTestId("world-frame-icon")).toHaveCount(0);
  await expect(page.getByTestId("world-backdrop")).toHaveCount(0);
  await page.goto(`/world/${worldId}/lore`);
  await expect(page.getByTestId("lore-destination")).toBeVisible();
  await expect(page.getByTestId("world-map")).toHaveCount(0);
}

test.describe("world views: the world's look", () => {
  test("the Game Master dresses the world, every member sees it, and it comes off again", async ({
    page,
    browser,
  }) => {
    // Two members, four uploads, two widths: more than the default allows.
    test.setTimeout(180_000);
    const suffix = uniqueSuffix();
    const worldId = await registerAndCreateWorld(
      page,
      `E2E Look ${suffix}`,
      "e2elook",
    );
    const player = await inviteAndJoinAsPlayer(browser, page, worldId);

    // Scenario 3: nothing set, nothing drawn, nothing broken.
    await expectPlain(page, worldId);
    await expectPlain(player, worldId);

    // Scenario 1: the Game Master sets all four from the settings.
    await page.goto(`/world/${worldId}/settings/system`);
    const card = page.getByTestId("world-look-card");
    await expect(card).toBeVisible({ timeout: 15_000 });
    await card
      .getByLabel("Set the world's icon")
      .setInputFiles(picture("icon", 300, 300, "#5a2a82"));
    await expectDrawn(card.getByTestId("world-look-preview-icon"));
    await card
      .getByLabel("Set the world's header")
      .setInputFiles(picture("header", 1600, 400, "#2a5a82"));
    await expectDrawn(card.getByTestId("world-look-preview-header"));
    await card
      .getByLabel("Set the world's background")
      .setInputFiles(picture("background", 1600, 900, "#2a8260"));
    await expectDrawn(card.getByTestId("world-look-preview-background"));
    await card
      .getByLabel("Set the world's map")
      .setInputFiles(picture("map", 2400, 1600, "#82602a"));
    await expectDrawn(card.getByTestId("world-look-preview-map"));
    const mapBefore = await card
      .getByTestId("world-look-preview-map")
      .getAttribute("src");

    // Scenario 4: a file that is not an image is refused in plain words,
    // and the map stays.
    await card.getByLabel("Replace the world's map").setInputFiles({
      name: "notes.txt",
      mimeType: "text/plain",
      buffer: Buffer.from("not a picture"),
    });
    await expect(card.getByTestId("world-look-status")).toContainText(
      "could not be read as an image",
    );
    await expect(card.getByTestId("world-look-preview-map")).toHaveAttribute(
      "src",
      mapBefore ?? "",
    );

    // Every member, at desktop and phone widths: the icon and the header
    // in the frame, the background behind the page.
    for (const viewer of [page, player]) {
      for (const width of [1280, 390]) {
        await viewer.setViewportSize({ width, height: 900 });
        await viewer.goto(`/world/${worldId}`);
        await expectDrawn(viewer.getByTestId("world-frame-icon"));
        const banner = viewer.getByTestId("world-frame-banner");
        await expectDrawn(banner.getByTestId("world-frame-banner-image"));
        await expect(banner.getByTestId("world-frame-home")).toBeVisible();
        await expect(viewer.getByTestId("world-backdrop")).toBeVisible();
        // The page never scrolls sideways for the banner.
        expect(
          await viewer.evaluate(
            () =>
              document.documentElement.scrollWidth <=
              document.documentElement.clientWidth,
          ),
        ).toBe(true);
      }
      await viewer.setViewportSize({ width: 1280, height: 900 });
    }

    // Scenario 2: the map leads the lore page and opens to zoom.
    await player.goto(`/world/${worldId}/lore`);
    const map = player.getByTestId("world-map");
    await expectDrawn(map.locator("img"));
    const mapTop = (await map.boundingBox())?.y ?? Infinity;
    const searchTop =
      (await player.getByTestId("lore-search").boundingBox())?.y ?? 0;
    expect(mapTop).toBeLessThan(searchTop);

    await player.getByTestId("world-map-open").click();
    const dialog = player.getByTestId("world-map-dialog");
    await expect(dialog).toBeVisible();
    await expectDrawn(dialog.getByTestId("world-map-image"));
    const scale = dialog.getByTestId("world-map-scale");
    await expect(scale).toHaveText("100%");
    await dialog.getByTestId("world-map-viewport").focus();
    await player.keyboard.press("+");
    await expect(scale).toHaveText("125%");
    await player.keyboard.press("+");
    await expect(scale).toHaveText("156%");
    await player.keyboard.press("0");
    await expect(scale).toHaveText("100%");
    await dialog.getByTestId("world-map-zoom-in").click();
    await expect(scale).toHaveText("125%");
    const viewport = dialog.getByTestId("world-map-viewport");
    const box = await viewport.boundingBox();
    if (box) {
      await player.mouse.move(box.x + box.width / 2, box.y + box.height / 2);
      await player.mouse.wheel(0, -400);
      await expect
        .poll(async () => parseInt((await scale.textContent()) ?? "0", 10))
        .toBeGreaterThan(125);
    }
    await player.keyboard.press("Escape");
    await expect(dialog).toHaveCount(0);

    // Taken off again, the world looks as it did.
    await page.goto(`/world/${worldId}/settings/system`);
    for (const role of ["icon", "header", "background", "map"]) {
      await card.getByTestId(`world-look-remove-${role}`).click();
      await expect(card.getByTestId(`world-look-empty-${role}`)).toBeVisible();
    }
    await expectPlain(page, worldId);
    await expectPlain(player, worldId);
  });
});
