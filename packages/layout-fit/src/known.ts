import type { Finding, KnownProblem, ScreenLabel } from "./types.ts";

/**
 * Spec 104 FR-016: problems accepted for now, each with its reason. A finding
 * that matches one is known; an entry no finding matched, in a run that
 * covered its screens, is stale and fails, so the record only shrinks.
 */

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
      entry.route === finding.screen?.route &&
      entry.rule === finding.rule &&
      entry.selector === finding.selector &&
      narrows(entry, finding.screen),
  );
}

export const entryKey = (entry: KnownProblem) =>
  [
    entry.route,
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
        (screen) => screen.route === entry.route && narrows(entry, screen),
      ),
  );
  const unreasoned = known.filter((entry) => !entry.reason?.trim());
  return { unknown, matched, stale, unreasoned };
}
