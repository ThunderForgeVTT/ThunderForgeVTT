import { globSync } from "node:fs";
import path from "node:path";
import { fileURLToPath } from "node:url";
import { expect, test } from "@playwright/test";
import { expectFits } from "@thunderforge/layout-fit";
import type { Covered, FixtureInput, Fixtures } from "./src/fixtures.ts";

/**
 * Spec 104 T038 (FR-016a, FR-019b): each component of `@thunderforge/ui`
 * proves itself alone. Every fixture, in each theme and input, is measured
 * at every width by resizing one page, through the same rules as the pages.
 * There is no known-problems record here: a component's finding is fixed in
 * the component.
 */
const here = path.dirname(fileURLToPath(import.meta.url));
const src = path.join(here, "src");
const WIDTHS = [320, 390, 768, 1024, 1440, 2560] as const;
const HEIGHT = 900;
const THEMES = ["light", "dark"] as const;
const INPUTS: FixtureInput[] = ["ordinary", "stress", "empty"];

const rel = (file: string) =>
  path.relative(src, file).split(path.sep).join("/");

const fixtureFiles = globSync("**/*.fixtures.tsx", { cwd: src }).map((f) =>
  path.join(src, f),
);
const loaded = await Promise.all(
  fixtureFiles.map(async (file) => {
    const mod = (await import(file)) as {
      fixtures: Fixtures;
      covered?: Covered;
    };
    return { module: rel(file).replace(/\.fixtures\.tsx$/, ".tsx"), ...mod };
  }),
);

const only = process.env.LAYOUT_COMPONENT;

for (const { module, fixtures } of loaded) {
  for (const [name, fixture] of Object.entries(fixtures)) {
    const key = `${module}#${name}`;
    if (only && !key.includes(only)) continue;
    for (const input of INPUTS) {
      if (!fixture[input]) continue;
      for (const theme of THEMES) {
        test(`${key} ${input} ${theme}`, async ({ page }) => {
          const errors: string[] = [];
          page.on("pageerror", (error) => errors.push(error.message));
          await page.emulateMedia({
            colorScheme: theme,
            reducedMotion: "reduce",
          });
          await page.setViewportSize({ width: WIDTHS[0], height: HEIGHT });
          const query = new URLSearchParams({ component: key, input, theme });
          await page.goto(`/?${query}`);
          await expect(page.locator("[data-fixture]")).toBeVisible();
          await page.evaluate(() => document.fonts.ready);
          expect(errors, "the fixture renders without errors").toEqual([]);
          for (const width of WIDTHS) {
            await page.setViewportSize({ width, height: HEIGHT });
            await test.step(`${width}px`, () =>
              expectFits(page, {
                screen: { component: key, width, theme, content: input },
              }));
          }
        });
      }
    }
  }
}

/**
 * FR-019b: every component the package exports has a fixture, or a line in
 * its fixture file's `covered` saying where it is rendered instead. Exports
 * that are not components (lower-case names: `buttonVariants`, `cn`) are
 * not asked for.
 */
test("every exported component has a fixture", async () => {
  test.skip(!!only, "a narrowed run checks only what it names");
  const accounted = new Set<string>();
  for (const { module, fixtures, covered } of loaded) {
    for (const name of [
      ...Object.keys(fixtures),
      ...Object.keys(covered ?? {}),
    ]) {
      accounted.add(`${module}#${name}`);
    }
  }
  const modules = globSync("**/*.tsx", { cwd: src }).filter(
    (f) => !f.endsWith(".fixtures.tsx") && !f.includes("__tests__"),
  );
  const missing: string[] = [];
  for (const file of modules) {
    const mod = (await import(path.join(src, file))) as Record<string, unknown>;
    for (const [name, value] of Object.entries(mod)) {
      if (!/^[A-Z]/.test(name)) continue;
      if (typeof value !== "function" && typeof value !== "object") continue;
      const key = `${rel(path.join(src, file))}#${name}`;
      if (!accounted.has(key)) missing.push(key);
    }
  }
  expect(
    missing,
    "each needs a fixture in its <file>.fixtures.tsx, or a `covered` line",
  ).toEqual([]);
});
