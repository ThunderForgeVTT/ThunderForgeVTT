import { test, type Page } from "@playwright/test";
import { axeFindings, settleAnimations } from "./a11y.ts";
import { knownMatch, selectorPattern } from "./known.ts";
import {
  blameInPage,
  describeInPage,
  measureInPage,
  outlineInPage,
} from "./measure.ts";
import { DOM_RULES, underPinnedChrome } from "./rules.ts";
import {
  ALL_RULES,
  type Box,
  type Finding,
  type FitRule,
  type KnownProblem,
  type RawFinding,
  type ScreenLabel,
} from "./types.ts";

export * from "./types.ts";
export { judgeKnown, knownMatch, entryKey, selectorPattern } from "./known.ts";
export { expectNoAxeViolations, WCAG_22_AA_TAGS } from "./a11y.ts";

/**
 * Spec 104: one measured check that a screen fits (contracts/layout-fit.md).
 */
export interface FitOptions {
  /** Check only this subtree (default: the whole document). */
  scope?: string;
  /** Rules to run (default: all). */
  rules?: readonly FitRule[];
  /** What this screen is, for the report and the known-problems match. */
  screen?: ScreenLabel;
  /** Elements left out of every rule but a11y (the board canvas). */
  ignore?: string[];
  /** Problems accepted for now; matching findings do not fail. */
  known?: readonly KnownProblem[];
  /** Findings `mountStream` collected at its landing positions. */
  extra?: readonly Finding[];
  /** Every finding, known ones included, before judging (for records). */
  onFindings?: (findings: Finding[]) => void;
}

export interface FitResult {
  findings: Finding[];
  unknown: Finding[];
}

async function waitForStillness(page: Page): Promise<void> {
  await page.evaluate(async () => {
    await document.fonts.ready;
    const frame = () =>
      new Promise((resolve) => requestAnimationFrame(resolve));
    let last = -1;
    for (let stable = 0; stable < 3; ) {
      await frame();
      const now = window.scrollY;
      stable = now === last ? stable + 1 : 0;
      last = now;
    }
  });
}

/** Where a jump left its section's heading, and the pinned bars over it. */
interface Landing {
  heading: Box;
  bars: Box[];
  vh: number;
}

/**
 * Where a jump came to rest: measured once the section's heading and the
 * scroll position have held still for several frames and a few hundred
 * milliseconds. Scroll position alone is not enough. A section above the
 * target that mounts or loads shifts the target without scrolling, and the
 * stream puts it back on the next frame; measured in between, a sound
 * landing reads as one far off. The measurement is taken in the same frame
 * as the last stillness check, so nothing can move in between. Where the
 * page rests is what is judged, so a landing that stays wrong still fails.
 * After ten seconds without rest it measures wherever the page is.
 */
async function landing(page: Page, sectionId: string): Promise<Landing | null> {
  return page.evaluate(async (id) => {
    await document.fonts.ready;
    const frame = () =>
      new Promise((resolve) => requestAnimationFrame(resolve));
    const headingOf = () => {
      const section = document.querySelector(`[data-section-id="${id}"]`);
      return section?.querySelector("h2") ?? section;
    };
    const place = () => {
      const heading = headingOf();
      const top = heading ? Math.round(heading.getBoundingClientRect().top) : 0;
      return `${Math.round(window.scrollY)}:${top}`;
    };
    const start = performance.now();
    let last = place();
    let since = start;
    let frames = 0;
    for (;;) {
      await frame();
      const now = place();
      if (now !== last) {
        last = now;
        since = performance.now();
        frames = 0;
        if (performance.now() - start < 10_000) continue;
      } else if (
        (++frames < 5 || performance.now() - since < 300) &&
        performance.now() - start < 10_000
      ) {
        continue;
      }
      const heading = headingOf();
      if (!heading) return null;
      const r = heading.getBoundingClientRect();
      const bars = [...document.querySelectorAll<HTMLElement>("body *")]
        .filter((el) => {
          const position = getComputedStyle(el).position;
          return position === "fixed" || position === "sticky";
        })
        .map((el) => el.getBoundingClientRect())
        .filter((b) => b.width > 0 && b.height > 0)
        .map((b) => ({
          x: b.left,
          y: b.top,
          width: b.width,
          height: b.height,
        }));
      return {
        heading: { x: r.left, y: r.top, width: r.width, height: r.height },
        bars,
        vh: window.innerHeight,
      };
    }
  }, sectionId);
}

/** Measure without judging: every finding, known ones included. */
export async function measureFit(
  page: Page,
  options: FitOptions = {},
): Promise<Finding[]> {
  const rules = new Set(options.rules ?? ALL_RULES);
  await settleAnimations(page, options.scope);
  await waitForStillness(page);
  const measurement = await page.evaluate(measureInPage, {
    scope: options.scope ?? null,
    ignore: options.ignore ?? [],
  });

  let raw: RawFinding[] = [];
  for (const [rule, check] of Object.entries(DOM_RULES)) {
    if (rules.has(rule as FitRule)) raw.push(...check(measurement));
  }
  // FR-013: name what makes the page wide, not the boxes it stretched.
  const stretched = raw.filter((f) => f.rule === "past-edge");
  if (
    stretched.length > 0 &&
    measurement.scrollWidth > measurement.viewport.width + 1
  ) {
    const causes = await page.evaluate(blameInPage);
    if (causes.length > 0) {
      const victims = await page.evaluate(
        describeInPage,
        stretched.map((f) => f.el),
      );
      const vw = measurement.viewport.width;
      raw = raw.filter((f) => f.rule !== "past-edge");
      for (const cause of causes) {
        raw.push({
          rule: "past-edge",
          el: cause.index,
          detail: `makes the page too wide: with it the page is ${cause.pageWidth}px in a ${vw}px viewport${
            victims.length
              ? `, stretching ${victims.slice(0, 3).join(", ")}${victims.length > 3 ? ", …" : ""}`
              : ""
          }`,
        });
      }
    }
  }
  const indices = [
    ...new Set(raw.flatMap((f) => [f.el, f.other ?? -1]).filter((i) => i >= 0)),
  ];
  const names = await page.evaluate(describeInPage, indices);
  const nameOf = new Map(indices.map((index, at) => [index, names[at]]));
  const boxOf = (index: number): Box | undefined =>
    measurement.elements[index]?.box;

  const findings: Finding[] = raw.map((f) => ({
    rule: f.rule,
    selector: f.el === -1 ? "html" : (nameOf.get(f.el) ?? "?"),
    box: f.el === -1 ? undefined : boxOf(f.el),
    ...(f.other !== undefined
      ? {
          other: {
            selector: nameOf.get(f.other) ?? "?",
            box: boxOf(f.other) as Box,
          },
        }
      : {}),
    detail: f.detail,
    screen: options.screen,
    _indices: [f.el, f.other ?? -1].filter((i) => i >= 0),
  }));

  if (rules.has("a11y")) {
    const a11y = await axeFindings(page, options.scope, options.ignore ?? []);
    findings.push(...a11y.map((f) => ({ ...f, screen: options.screen })));
  }
  for (const f of options.extra ?? []) {
    if (rules.has(f.rule)) findings.push({ ...f, screen: options.screen });
  }
  return findings;
}

const fmtBox = (box?: Box) =>
  box
    ? `@ ${Math.round(box.x)},${Math.round(box.y)} ${Math.round(box.width)}×${Math.round(box.height)}`
    : "";

export const fmtScreen = (screen?: ScreenLabel) =>
  screen
    ? [
        screen.route ?? screen.component,
        `${screen.width}px`,
        screen.theme,
        screen.content,
        screen.role,
      ]
        .filter(Boolean)
        .join(" · ")
    : "(screen)";

/** FR-013: one line per finding, readable without opening the code. */
export function formatFinding(f: Finding): string {
  const other = f.other
    ? `\n      ${f.rule === "overlap" ? "overlaps" : "widest"} ${f.other.selector} ${fmtBox(f.other.box)}`
    : "";
  return `  ${f.rule} · ${fmtScreen(f.screen)}\n      ${f.selector} ${fmtBox(f.box)}\n      ${f.detail}${other}`;
}

/**
 * Measure, then fail on every finding that is not a known problem, listing
 * them all, with a screenshot of the offending elements outlined.
 */
export async function expectFits(
  page: Page,
  options: FitOptions = {},
): Promise<FitResult> {
  const findings = await measureFit(page, options);
  options.onFindings?.(strip(findings));
  const unknown = findings.filter(
    (f) => !options.known || !knownMatch(f, options.known),
  );
  if (unknown.length > 0) {
    const indices = unknown.flatMap(
      (f) => (f as Finding & { _indices?: number[] })._indices ?? [],
    );
    try {
      await page.evaluate(outlineInPage, indices);
      const file = test.info().outputPath("layout-fit.png");
      await page.screenshot({ path: file, fullPage: true });
      await page.evaluate(outlineInPage, []);
      await test.info().attach(`layout-fit ${fmtScreen(options.screen)}`, {
        path: file,
        contentType: "image/png",
      });
    } catch (error) {
      // A screenshot that cannot be taken costs the picture, not the report.
      console.warn(`layout-fit: no screenshot: ${(error as Error).message}`);
    }
    // Fifty rows with one problem read as one problem, counted.
    const groups = new Map<string, Finding[]>();
    for (const f of unknown) {
      const key = `${f.rule} ${selectorPattern(f.selector)}`;
      groups.set(key, [...(groups.get(key) ?? []), f]);
    }
    const lines = [...groups.values()].map((group) =>
      group.length === 1
        ? formatFinding(group[0])
        : `${formatFinding(group[0])}\n      (and ${group.length - 1} more like it: ${selectorPattern(group[0].selector)})`,
    );
    throw new Error(
      `${unknown.length} layout problem(s) on ${fmtScreen(options.screen)}:\n${lines.join("\n")}`,
    );
  }
  return { findings: strip(findings), unknown: [] };
}

const strip = (findings: Finding[]) =>
  findings.map((f) => {
    const { _indices: _, ...rest } = f as Finding & { _indices?: number[] };
    return rest;
  });

/**
 * Spec 104 R9: scroll a section-stream page through every nav entry, so each
 * lazily mounted section is on the page before measuring, and check at each
 * landing that the section's heading is not under pinned chrome (FR-011).
 * Returns those findings for `expectFits`'s `extra`.
 */
export async function mountStream(
  page: Page,
  screen?: ScreenLabel,
): Promise<Finding[]> {
  const ids = await page.evaluate(() =>
    [
      ...document.querySelectorAll<HTMLElement>(
        "[data-section-link]:not([data-section-destination])",
      ),
    ]
      .filter(
        (el) => el.getClientRects().length > 0 && el.offsetParent !== null,
      )
      // A link to a page of its own (spec 105: lore, the compendium's
      // kinds, a player's character) leaves the page, even where a preview
      // section shares its id; only links that land here are measured.
      .map((el) => el.getAttribute("data-section-link") ?? ""),
  );
  const findings: Finding[] = [];
  for (const id of [...new Set(ids)]) {
    const link = page.locator(`[data-section-link="${id}"]:visible`).first();
    await link.click();
    const section = page.locator(`[data-section-id="${id}"]`);
    // An entry can lead off the page for this reader even when it is a
    // section for others (spec 105: a player with no character is sent to
    // choose one). The stream's sections leaving the page says so; go back
    // and measure the rest.
    const outcome = await Promise.race([
      section.waitFor().then(() => "here" as const),
      page
        .locator("[data-section-id]")
        .first()
        .waitFor({ state: "detached" })
        .then(() => "left" as const),
    ]);
    if (outcome === "left") {
      await page.goBack();
      const back = await page
        .locator("[data-section-id]")
        .first()
        .waitFor({ timeout: 15_000 })
        .then(() => true)
        .catch(() => false);
      if (!back) break;
      continue;
    }
    await page
      .locator(`[data-section-id="${id}"] [aria-busy="true"]`)
      .first()
      .waitFor({ state: "detached", timeout: 15_000 })
      .catch(() => undefined);
    const at = await landing(page, id);
    if (!at) continue;
    const problem = underPinnedChrome(at.heading, at.bars, at.vh);
    if (problem) {
      findings.push({
        rule: "under-pinned-chrome",
        selector: `[data-section-id="${id}"] h2`,
        box: at.heading,
        detail: `landing on section "${id}": ${problem}`,
        screen,
      });
    }
  }
  // A key ends the stream's hold on its last landing, as it does for a
  // reader; held, the page would be put back there.
  await page.keyboard.press("Shift");
  await page.evaluate(() => window.scrollTo({ top: 0, behavior: "instant" }));
  return findings;
}
