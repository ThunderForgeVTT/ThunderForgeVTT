/**
 * Spec 104: what a fit check measures and what it reports.
 *
 * Measuring happens in the browser (`measure.ts`), judging happens here in
 * plain data, so every rule can be proven by a node test without a browser.
 */

/** A box in document coordinates (CSS px), the page scrolled fully left. */
export interface Box {
  x: number;
  y: number;
  width: number;
  height: number;
}

export type FitRule =
  | "sideways-scroll"
  | "past-edge"
  | "clipped-text"
  | "overlap"
  | "tap-size"
  | "a11y"
  | "under-pinned-chrome"
  | "page-cap";

export const ALL_RULES: readonly FitRule[] = [
  "sideways-scroll",
  "past-edge",
  "clipped-text",
  "overlap",
  "tap-size",
  "a11y",
  "under-pinned-chrome",
  "page-cap",
];

/** What a screen is: a route or a component, at a width, theme and so on. */
export interface ScreenLabel {
  route?: string;
  component?: string;
  width: number;
  theme?: string;
  content?: string;
  role?: string;
}

export interface Finding {
  rule: FitRule;
  /** A CSS selector for the offending element, unique on the page. */
  selector: string;
  box?: Box;
  /** The second element, for `overlap`. */
  other?: { selector: string; box: Box };
  detail: string;
  screen?: ScreenLabel;
}

/** One rendered element, as the browser measured it. */
export interface MeasuredElement {
  /** Index into the measurement; findings refer to elements by it. */
  i: number;
  /** Index of the nearest measured ancestor, -1 for none. */
  parent: number;
  tag: string;
  box: Box;
  /**
   * The part of `box` left visible by every clipping or scrolling ancestor
   * (the document itself excepted); null when nothing of it is.
   */
  vis: Box | null;
  /** An ancestor other than the document clips or scrolls it sideways. */
  clippedX: boolean;
  /** The box after only `overflow: hidden | clip` ancestors, for cut text. */
  hiddenClip: Box | null;
  /** The nearest ancestor hiding overflow sideways (index), -1 for none. */
  hiddenBy: number;
  /** Index of the outermost fixed or sticky element it is in (or is); -1. */
  pinnedRoot: number;
  interactive: boolean;
  /**
   * The line boxes of an interactive element that wraps across lines (an
   * inline link). Its bounding box spans every line, and would "overlap"
   * whatever shares its first or last line; the lines themselves do not.
   */
  lines?: Box[];
  /**
   * How far it scrolls sideways when that is only because it scrolls down:
   * `overflow-y` other than `visible` turns an authored `overflow-x:
   * visible` into `auto`. Absent when it does not, or means to.
   */
  strayScrollX?: number;
  /** A link inside running text, exempt from target size (WCAG 2.5.8). */
  inlineLink: boolean;
  /** Excluded from overlap and past-edge by the caller (the board canvas). */
  ignored: boolean;
  /** Present when the element holds text of its own. */
  text?: {
    /** Its own overflow cuts or ellipsises its text. */
    clips: boolean;
    /** Its text is wider (or, line-clamped, taller) than its box. */
    overflows: boolean;
    /** The full text is available as a title or accessible name. */
    full: boolean;
  };
}

export interface Measurement {
  viewport: { width: number; height: number };
  /** `document.scrollingElement.scrollWidth`. */
  scrollWidth: number;
  elements: MeasuredElement[];
  /** `--page-max` in px, when the page defines it. */
  pageMax: number | null;
  /** Indices of the `main` landmark's direct children. */
  mainChildren: number[];
}

/** A finding before its element indices are turned into selectors. */
export interface RawFinding {
  rule: FitRule;
  el: number;
  other?: number;
  detail: string;
}

/** A problem accepted for now, with the reason (FR-016). */
export interface KnownProblem {
  /** One route, or several that render the same page (`/world/:id/staging`). */
  route: string | string[];
  rule: FitRule;
  selector: string;
  width?: number;
  theme?: string;
  content?: string;
  role?: string;
  reason: string;
}
