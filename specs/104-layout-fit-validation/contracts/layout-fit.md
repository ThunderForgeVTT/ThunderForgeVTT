# Contract: `@thunderforge/layout-fit`

The one fit check, used by the page suite, the component suite and the
existing e2e specs that used to measure layout themselves (FR-019).

## `expectFits(page, options?)`

```ts
interface FitOptions {
  /** Restrict the checks to this subtree (default: the whole document). */
  scope?: string;
  /** Rules to run (default: all). */
  rules?: FitRule[];
  /** What this screen is, for reports and the known-problems match. */
  screen?: ScreenLabel;
  /** Selectors excluded from overlap and past-edge rules (the board canvas). */
  ignore?: string[];
  /** Known problems to match findings against (page suites only). */
  known?: KnownProblem[];
}

type FitRule =
  | "sideways-scroll" | "past-edge" | "clipped-text" | "overlap"
  | "tap-size" | "a11y" | "under-pinned-chrome" | "page-cap";
```

Behaviour:

- Waits for `document.fonts.ready` and two animation frames, then measures.
- Throws one assertion error listing every unknown finding (not only the
  first), each as `rule · screen · selector · box · detail`, and attaches a
  screenshot with each offending element outlined to the test.
- Returns the findings, known ones included, so a suite can report them and
  detect stale known problems.

## `measureFit(page, options?)`

Same measurements, no assertion: returns `Finding[]`. Used by the suites to
collect findings across screens before judging stale records.

## `mountStream(page)`

Scrolls a section-stream page through every nav entry
(`[data-section-link]`), waits until no section shows its placeholder
(`[aria-busy="true"]` inside `[data-section-id]`), and returns the landing
positions visited, for the `under-pinned-chrome` rule.

## `judgeKnown(findings, known, coveredScreens)`

Returns `{ unknown, matched, stale, unreasoned }`. A suite fails when any of
`unknown`, `stale` or `unreasoned` is non-empty.

## Stability

Rules and their names are part of the contract: renaming a rule invalidates
every known-problems record naming it, so a rename updates the records in the
same change.
