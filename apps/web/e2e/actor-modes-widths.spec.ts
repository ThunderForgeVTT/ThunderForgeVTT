import { expect, test } from "./fixtures/test";
import { registerAndCreateWorld, setWorldSystem } from "./fixtures/helpers";
import { expectNoSidewaysScroll } from "./fixtures/layout";
import { expectNoAxeViolations } from "./fixtures/axe";
import {
  createCharacter,
  fillFifthEdition,
  openCharacter,
  shot,
  writeSlot,
} from "./fixtures/characterModes";

/**
 * Spec 120 FR-007 / SC-002: the character page in both modes, for a 5e and
 * a Roll for Shoes character, at phone, tablet, laptop, desktop and wide
 * widths: no sideways scroll, and the header, the sheet and the rail all on
 * screen. One column on a phone; rail beside the sheet from a laptop up.
 */

const WIDTHS = [360, 390, 768, 1280, 1920, 2560] as const;

test.describe.configure({ mode: "serial" });

test("both modes fit every width, for a 5e and a Roll for Shoes character", async ({
  page,
}) => {
  test.setTimeout(300_000);
  const worldId = await registerAndCreateWorld(
    page,
    "Modes Widths",
    "e2emodew",
  );
  await setWorldSystem(page, worldId, "dnd5e");
  const fifth = await createCharacter(page, worldId, {
    label: "Thessaly Ironwood-Marchbanks of the Long Unbroken Name",
    gameSystemId: "dnd5e",
  });
  await fillFifthEdition(page, fifth);

  for (const width of WIDTHS) {
    await page.setViewportSize({ width, height: 900 });
    for (const mode of ["view", "edit"] as const) {
      await openCharacter(page, worldId, fifth, mode);
      await expect(page.getByTestId("dnd5e-actor-sheet")).toBeVisible({
        timeout: 15_000,
      });
      await expectNoSidewaysScroll(page, `5e ${mode} @${width}`);
      await expect(page.getByTestId("actor-view-column-a")).toBeVisible();
      await expect(page.getByTestId("actor-view-column-b")).toBeVisible();
      if (mode === "view") {
        await expect(page.getByTestId("dnd5e-notes")).toHaveAttribute(
          "data-markdown",
          "rendered",
          { timeout: 15_000 },
        );
      }
      // One column on a phone; the rail beside the sheet from 1280 up.
      const a = await page.getByTestId("actor-view-column-a").boundingBox();
      const b = await page.getByTestId("actor-view-column-b").boundingBox();
      if (a && b) {
        if (width < 1024) expect(b.y).toBeGreaterThan(a.y);
        else expect(b.x).toBeGreaterThan(a.x);
      }
      if ([390, 1280, 2560].includes(width)) {
        await shot(page, `5e-${mode}-${width}`);
      }
    }
  }
  await openCharacter(page, worldId, fifth, "view");
  await expectNoAxeViolations(page);

  // Roll for Shoes: the same page around another system's sheet, in a
  // world of its own (a world with characters does not change system).
  await page.goto("/worlds/create");
  await page.locator("#world-name").fill("Modes Widths Shoes");
  await page.getByRole("button", { name: /create world/i }).click();
  await page.waitForURL(/\/world\/[^/]+$/, { timeout: 15_000 });
  const shoesWorld = new URL(page.url()).pathname.split("/").pop()!;
  await setWorldSystem(page, shoesWorld, "roll_for_shoes");
  const shoes = await createCharacter(page, shoesWorld, {
    label: "Barefoot",
    gameSystemId: "roll_for_shoes",
  });
  await writeSlot(
    page,
    shoes,
    "trait_data",
    { description: "A **lucky** goat-herd.\n\n- owns one boot" },
    "roll_for_shoes",
  );
  for (const width of [360, 1280, 2560] as const) {
    await page.setViewportSize({ width, height: 900 });
    for (const mode of ["view", "edit"] as const) {
      await openCharacter(page, shoesWorld, shoes, mode);
      await expect(page.getByTestId("rfs-sheet")).toBeVisible({
        timeout: 15_000,
      });
      await expectNoSidewaysScroll(page, `rfs ${mode} @${width}`);
      if (mode === "view") {
        const description = page.getByTestId("rfs-description");
        await expect(description.locator("strong")).toHaveText("lucky", {
          timeout: 15_000,
        });
      }
      if (width !== 2560) await shot(page, `rfs-${mode}-${width}`);
    }
  }
});
