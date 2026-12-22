import { expect, test, type Page } from "@playwright/test";

/**
 * SectionStream's behaviour, in the component harness: what a reader does
 * with the stream. Layout is `layout.spec.ts`'s business.
 */
const open = async (page: Page) => {
  await page.setViewportSize({ width: 390, height: 844 });
  const query = new URLSearchParams({
    component: "section-stream/SectionStream.tsx#SectionStream",
    input: "stress",
    theme: "light",
  });
  await page.goto(`/?${query}`);
  await expect(page.getByTestId("nav-section-6")).toBeVisible();
};

/** The landed heading's offset from where a jump puts it; 0 is on target. */
const offTarget = (page: Page, id: string) =>
  page.evaluate((sectionId) => {
    const section = document.getElementById(`section-${sectionId}`)!;
    const margin = parseFloat(getComputedStyle(section).scrollMarginTop);
    return Math.round(section.getBoundingClientRect().top - margin);
  }, id);

/**
 * Wait for the jump to land on `id`. A landing is a state to wait for, not a
 * time: "at rest" only means the page did not move for 400ms, which a smooth
 * scroll stalled on a loaded machine also satisfies, mid-flight and before
 * the jump has settled and corrected itself (this read 15, 83 and 1778 px off
 * in `make ci`).
 */
const landedOn = (page: Page, id: string) =>
  expect
    .poll(async () => Math.abs(await offTarget(page, id)), { timeout: 15_000 })
    .toBeLessThanOrEqual(4);

const atRest = (page: Page) =>
  expect
    .poll(async () => {
      const a = await page.evaluate(() => window.scrollY);
      await page.waitForTimeout(400);
      return a === (await page.evaluate(() => window.scrollY));
    })
    .toBe(true);

test("a landing moved by anything but the reader is put back once the page rests", async ({
  page,
}) => {
  await open(page);
  await page.getByTestId("nav-section-6").click();
  await landedOn(page, "section-6");
  await atRest(page);

  // What a stalled smooth scroll did in CI: the page carried on moving after
  // the jump had settled, and came to rest far past the section.
  await page.evaluate(() => window.scrollBy({ top: 700, behavior: "instant" }));
  await landedOn(page, "section-6");
});

test("the reader taking over ends the hold: a key, then a scroll stays put", async ({
  page,
}) => {
  await open(page);
  await page.getByTestId("nav-section-6").click();
  await atRest(page);
  await page.keyboard.press("Tab");
  await page.evaluate(() => window.scrollBy({ top: 700, behavior: "instant" }));
  await atRest(page);
  expect(await offTarget(page, "section-6")).toBeLessThan(-600);
});
