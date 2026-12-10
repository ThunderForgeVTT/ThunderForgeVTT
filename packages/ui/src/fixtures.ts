import type { ReactNode } from "react";

/**
 * Spec 104 US8: how a component is rendered alone for its layout suite.
 *
 * A component's fixtures live beside it, in `<Name>.fixtures.tsx`, keyed by
 * the export they render. `ordinary` is what it usually holds; `stress` is
 * the worst it should survive (long unbroken words, many items, a narrow
 * container); `empty` is what it shows with nothing. `container` is the
 * width, in CSS px, of the box the fixture renders in; without it the
 * fixture takes the viewport's width. Every width the suite checks is
 * clamped to the viewport, so a fixed-width container is not itself a
 * finding.
 */
export interface Fixture {
  ordinary: () => ReactNode;
  stress: () => ReactNode;
  empty?: () => ReactNode;
  container?: number;
}

export type Fixtures = Record<string, Fixture>;

/**
 * Exports a fixture file does not render on their own, each with where it
 * is rendered instead (`DialogClose`: "inside the Dialog fixture") or why
 * it renders nothing (a provider, a hook). The suite fails naming any
 * export that has neither a fixture nor a line here.
 */
export type Covered = Record<string, string>;

export type FixtureInput = "ordinary" | "stress" | "empty";
