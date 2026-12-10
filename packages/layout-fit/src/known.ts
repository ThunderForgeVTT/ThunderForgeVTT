import type { Finding, KnownProblem, ScreenLabel } from "./types.ts";

/**
 * Spec 104 FR-016: problems accepted for now, each with its reason. A finding
 * that matches one is known; an entry no finding matched, in a run that
 * covered its screens, is stale and fails, so the record only shrinks.
 */

/**
 * A selector as a pattern: list positions (`:nth-of-type(7)`) and generated
 * ids in test ids become wildcards, so fifty rows with one problem are one
 * finding and one known entry. Entries may write `nth-of-type(n)` and `*`.
 */
export function selectorPattern(selector: string): string {
  return selector
    .replace(/:nth-of-type\(\d+\)/g, ":nth-of-type(n)")
    .replace(/:nth-child\(\d+\)/g, ":nth-child(n)")
    .replace(
      /[0-9a-f]{8}-[0-9a-f]{4}-[0-9a-f]{4}-[0-9a-f]{4}-[0-9a-f]{12}/g,
      "*",
    );
}

function selectorMatches(entry: string, selector: string): boolean {
  if (entry === selector) return true;
  const pattern = selectorPattern(entry);
  if (!pattern.includes("*") && !pattern.includes("(n)")) {
    return pattern === selectorPattern(selector);
  }
  const regex = new RegExp(
    `^${pattern
      .split("*")
      .map((part) =>
        part
          .replace(/[.*+?^${}()|[\]\\]/g, "\\$&")
          .replace(/nth-of-type\\\(n\\\)/g, "nth-of-type\\(\\d+\\)")
          .replace(/nth-child\\\(n\\\)/g, "nth-child\\(\\d+\\)"),
      )
      .join('[^"\\]]*')}$`,
  );
  return regex.test(selector);
}

const routes = (entry: KnownProblem) =>
  Array.isArray(entry.route) ? entry.route : [entry.route];

const narrows = (entry: KnownProblem, screen: ScreenLabel | undefined) =>
  screen !== undefined &&
  (entry.width === undefined || entry.width === screen.width) &&
  (entry.theme === undefined || entry.theme === screen.theme) &&
  (entry.content === undefined || entry.content === screen.content) &&
  (entry.role === undefined || entry.role === screen.role);

export function knownMatch(
  finding: Finding,
  known: readonly KnownProblem[],
): KnownProblem | undefined {
  return known.find(
    (entry) =>
      routes(entry).includes(finding.screen?.route ?? "") &&
      entry.rule === finding.rule &&
      selectorMatches(entry.selector, finding.selector) &&
      narrows(entry, finding.screen),
  );
}

export const entryKey = (entry: KnownProblem) =>
  [
    routes(entry).join(","),
    entry.rule,
    entry.selector,
    entry.width ?? "*",
    entry.theme ?? "*",
    entry.content ?? "*",
    entry.role ?? "*",
  ].join(" | ");

export interface Judgement {
  unknown: Finding[];
  matched: Finding[];
  stale: KnownProblem[];
  unreasoned: KnownProblem[];
}

/**
 * `covered` lists every screen the run measured; an entry is only stale when
 * at least one covered screen is one it could have matched.
 */
export function judgeKnown(
  findings: readonly Finding[],
  known: readonly KnownProblem[],
  covered: readonly ScreenLabel[],
): Judgement {
  const unknown: Finding[] = [];
  const matched: Finding[] = [];
  const used = new Set<KnownProblem>();
  for (const finding of findings) {
    const entry = knownMatch(finding, known);
    if (entry) {
      matched.push(finding);
      used.add(entry);
    } else {
      unknown.push(finding);
    }
  }
  const stale = known.filter(
    (entry) =>
      !used.has(entry) &&
      covered.some(
        (screen) =>
          routes(entry).includes(screen.route ?? "") && narrows(entry, screen),
      ),
  );
  const unreasoned = known.filter((entry) => !entry.reason?.trim());
  return { unknown, matched, stale, unreasoned };
}
