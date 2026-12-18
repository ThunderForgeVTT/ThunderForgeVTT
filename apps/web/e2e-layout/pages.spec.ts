import { readFileSync } from "node:fs";
import path from "node:path";
import { expect, test, type Page } from "@playwright/test";
import {
  expectFits,
  mountStream,
  type KnownProblem,
  type ScreenLabel,
} from "@thunderforge/layout-fit";
import { installMock } from "./mock/server";
import { DEMO_ORIGIN } from "./playwright.config";
import { covered, type CoveredRoute } from "./routes";
import { HEIGHT, routeSelected, screensFor, type Screen } from "./screens";
import { recordScreen } from "./record";
import { seedDemoWorld } from "./demo";
import { repoRoot } from "./repo";

/**
 * Spec 104: every covered route at every selected screen, measured by the
 * one fit check. A page that asks for something nothing answers, or throws,
 * fails too: a layout measured over an error page proves nothing.
 */

const KNOWN: KnownProblem[] = JSON.parse(
  readFileSync(
    path.join(repoRoot(), "apps/web/e2e-layout/known-problems.json"),
    "utf8",
  ),
) as KnownProblem[];

/** A fixed instant, so relative times ("3 days ago") never change. */
const NOW = new Date("2026-12-10T12:00:00Z");

async function settle(page: Page) {
  await page.waitForLoadState("networkidle");
  // A page that never rendered has nothing to overflow; that is a failure,
  // not a pass.
  await expect(page.locator("#root > *").first()).toBeVisible();
  await expect(page.locator("#root")).not.toHaveText(/^\s*$/);
  await page
    .getByTestId("page-loader")
    .waitFor({ state: "detached", timeout: 20_000 });
  await page
    .locator('main [aria-busy="true"]')
    .first()
    .waitFor({ state: "detached", timeout: 20_000 })
    .catch(() => undefined);
}

function urlFor(route: CoveredRoute, screen: Screen): string {
  const url = route.url ?? route.path;
  return route.host === "demo" ? `${DEMO_ORIGIN}/demo${url}` : url;
  void screen;
}

/**
 * `LAYOUT_SHARD=i/n` (set by `scripts/layout-full.mjs`) keeps every n-th
 * screen. Playwright's own `--shard` hands each shard a contiguous run of
 * tests, which put every stress-content world page in one shard: 14 minutes
 * against 3.5 for the others. Dealt round-robin, each shard gets a mix.
 */
const [shardIndex, shardCount] = (process.env.LAYOUT_SHARD ?? "1/1")
  .split("/")
  .map(Number);
let dealt = 0;
const mine = () => dealt++ % shardCount === shardIndex - 1;

for (const route of covered().filter(routeSelected)) {
  const screens = screensFor(route).filter(mine);
  if (screens.length === 0) continue;
  test.describe(route.path, () => {
    for (const screen of screens) {
      const name = `${screen.width} ${screen.theme} ${screen.content} ${screen.role}`;
      test(name, async ({ page }) => {
        const label: ScreenLabel = { route: route.path, ...screen };
        const problems: string[] = [];
        page.on("pageerror", (error) =>
          problems.push(`page error: ${error.message}`),
        );

        await page.setViewportSize({
          width: screen.width,
          height: HEIGHT[screen.width],
        });
        await page.emulateMedia({
          colorScheme: screen.theme,
          reducedMotion: "reduce",
        });
        await page.clock.install({ time: NOW });
        if (route.host === "web") {
          await installMock(page, {
            content: screen.content,
            role: screen.role,
            setup: route.setup,
            flags: route.flags,
            onUnanswered: (what) => problems.push(what),
          });
        } else {
          await seedDemoWorld(page, screen);
        }

        await page.goto(urlFor(route, screen));
        await settle(page);
        if (screen.theme === "dark") {
          await expect(page.locator("html")).toHaveClass(/\bdark\b/);
        }

        const extra = route.stream ? await mountStream(page, label) : [];
        expect(problems, `the page could not be rendered from mocks`).toEqual(
          [],
        );
        await expectFits(page, {
          screen: label,
          known: KNOWN,
          extra,
          ignore: route.ignore,
          onFindings: (findings) => recordScreen(label, findings),
        });
      });
    }
  });
}
