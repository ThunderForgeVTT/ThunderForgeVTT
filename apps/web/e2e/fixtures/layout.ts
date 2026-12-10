import type { Page } from "@playwright/test";
import { expectFits } from "@thunderforge/layout-fit";

/**
 * Spec 104 US7: the page does not scroll sideways. One measurement shared
 * with the layout suite (`apps/web/e2e-layout`), in place of each spec's own
 * `scrollWidth` comparison; when it fails it names the element that makes
 * the page wide, not just that something does.
 *
 * Only the width rules: these specs run against the real stack, where the
 * layout suite's other rules and its known-problems record do not apply.
 */
export async function expectNoSidewaysScroll(
  page: Page,
  what?: string,
): Promise<void> {
  await expectFits(page, {
    rules: ["sideways-scroll", "past-edge"],
    screen: {
      ...(what ? { route: what } : {}),
      width: page.viewportSize()?.width ?? 0,
    },
  });
}
