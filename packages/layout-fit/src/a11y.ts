import AxeBuilder from "@axe-core/playwright";
import type { Page } from "@playwright/test";
import type { Finding } from "./types.ts";

/**
 * WCAG 2.2 AA by axe's tags: the A and AA rules of 2.0, 2.1 and 2.2, contrast
 * included. Axe's "best-practice" rules are left out: they are advice, not
 * the standard, and a check that fails on advice gets switched off.
 *
 * Moved here from `apps/web/e2e/fixtures/axe.ts` (spec 051), which now
 * re-exports `expectNoAxeViolations` from this package.
 */
export const WCAG_22_AA_TAGS = [
  "wcag2a",
  "wcag2aa",
  "wcag21a",
  "wcag21aa",
  "wcag22aa",
];

/**
 * Let entrance animations finish first. A result that fades in is checked
 * half-transparent otherwise, and fails contrast on text that passes once it
 * has arrived. Endless animations (spinners) never finish and are left alone.
 */
export async function settleAnimations(
  page: Page,
  scope?: string | null,
): Promise<void> {
  await page.evaluate(async (selector) => {
    const root = selector ? document.querySelector(selector) : document.body;
    const running = (root ?? document.body)
      .getAnimations({ subtree: true })
      .filter(
        (animation) =>
          animation.effect?.getComputedTiming().iterations !== Infinity,
      );
    await Promise.all(
      running.map((animation) => animation.finished.catch(() => undefined)),
    );
  }, scope ?? null);
}

/** Axe's own explanation, first line: for contrast it carries the ratio. */
const summary = (text?: string) =>
  (text ?? "")
    .split("\n")
    .map((line) => line.trim())
    .filter((line) => line && !/^Fix (any|all)/.test(line))[0] ?? "";

const key = (target: unknown[]) => target.map(String).join(" >>> ");

/**
 * Two axe rules whose premise an open Radix layer removes (spec 104 US8):
 *
 * - `aria-hidden-focus` on what a modal layer hides (`#root` behind an
 *   open Select or modal menu). The rule guards against focus landing on
 *   hidden content; while Radix's focus guards are in the page, focus is
 *   trapped in the layer and cannot. Radix Select has no way not to hide.
 * - `scrollable-region-focusable` on an open `menu` or `listbox` (or
 *   inside one). Its items are reached with the arrow keys (roving focus,
 *   `tabindex=-1`), which scrolls the region; axe counts only tab stops.
 *
 * Anything else these rules find is still a finding.
 */
async function heldByOpenLayer(
  page: Page,
  violations: Array<{ id: string; nodes: Array<{ target: unknown[] }> }>,
): Promise<Set<string>> {
  const asked = violations.flatMap((violation) =>
    violation.id === "aria-hidden-focus" ||
    violation.id === "scrollable-region-focusable"
      ? violation.nodes.map((node) => ({
          id: violation.id,
          selector: node.target.length === 1 ? String(node.target[0]) : null,
          key: `${violation.id} ${key(node.target)}`,
        }))
      : [],
  );
  if (asked.length === 0) return new Set();
  const held = await page.evaluate((nodes) => {
    const trapped = document.querySelector("[data-radix-focus-guard]") !== null;
    return nodes
      .filter(({ id, selector }) => {
        if (id === "aria-hidden-focus") return trapped;
        const el = selector ? document.querySelector(selector) : null;
        return el?.closest('[role="menu"], [role="listbox"]') != null;
      })
      .map(({ key }) => key);
  }, asked);
  return new Set(held);
}

export async function axeFindings(
  page: Page,
  scope?: string | null,
  exclude: string[] = [],
): Promise<Finding[]> {
  let builder = new AxeBuilder({ page }).withTags(WCAG_22_AA_TAGS);
  if (scope) builder = builder.include(scope);
  for (const selector of exclude) builder = builder.exclude(selector);
  const { violations } = await builder.analyze();
  const held = await heldByOpenLayer(page, violations);
  return violations.flatMap((violation) =>
    violation.nodes
      .filter((node) => !held.has(`${violation.id} ${key(node.target)}`))
      .map((node) => ({
        rule: "a11y" as const,
        selector: node.target.map((part) => String(part)).join(" >>> "),
        detail: `${violation.id} [${violation.impact ?? "unknown"}]: ${violation.help}\n      ${summary(node.failureSummary)}\n      ${node.html.replace(/\s+/g, " ").slice(0, 160)}`,
      })),
  );
}

/** The spec 051 helper, kept for the specs that call it. */
export async function expectNoAxeViolations(
  page: Page,
  selector?: string,
): Promise<void> {
  await settleAnimations(page, selector);
  const findings = await axeFindings(page, selector);
  if (findings.length === 0) return;
  const report = findings
    .map((finding) => `  ${finding.detail}\n    - ${finding.selector}`)
    .join("\n");
  throw new Error(
    `axe found ${findings.length} WCAG 2.2 AA violation(s)${
      selector === undefined ? "" : ` within ${selector}`
    }:\n${report}`,
  );
}
