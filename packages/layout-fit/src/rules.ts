import type { Box, MeasuredElement, Measurement, RawFinding } from "./types.ts";

/**
 * Spec 104 FR-006 to FR-012: the fit rules, as plain functions of a
 * measurement. Each returns raw findings (element indices); `index.ts` turns
 * them into selectors.
 */

/** Sub-pixel layout rounds; a pixel either way is not a defect. */
const TOLERANCE = 1;
/** WCAG 2.5.8 Target Size (Minimum). */
export const MIN_TARGET = 24;

const right = (box: Box) => box.x + box.width;
const bottom = (box: Box) => box.y + box.height;

export function intersection(a: Box, b: Box): Box | null {
  const x = Math.max(a.x, b.x);
  const y = Math.max(a.y, b.y);
  const r = Math.min(right(a), right(b));
  const btm = Math.min(bottom(a), bottom(b));
  if (r - x <= 0 || btm - y <= 0) return null;
  return { x, y, width: r - x, height: btm - y };
}

function isAncestor(
  elements: MeasuredElement[],
  ancestor: number,
  of: number,
): boolean {
  for (let at = elements[of].parent; at !== -1; at = elements[at].parent) {
    if (at === ancestor) return true;
  }
  return false;
}

/**
 * FR-006: the document never scrolls sideways, and neither does a box that
 * only scrolls sideways because it scrolls down (a rail whose label is too
 * long for it). A box meant to scroll sideways, a wide table in
 * `overflow-x: auto`, is not one of them.
 */
export function sidewaysScroll(m: Measurement): RawFinding[] {
  const found: RawFinding[] = [];
  const excess = m.scrollWidth - m.viewport.width;
  if (excess > TOLERANCE) {
    found.push({
      rule: "sideways-scroll",
      el: -1,
      detail: `the page is ${m.scrollWidth}px wide in a ${m.viewport.width}px viewport (${excess}px sideways scroll)`,
    });
  }
  for (const el of m.elements) {
    const stray = el.strayScrollX ?? 0;
    if (el.ignored || stray <= TOLERANCE) continue;
    found.push({
      rule: "sideways-scroll",
      el: el.i,
      detail: `scrolls sideways by ${stray}px, only because it scrolls down: its content is wider than it`,
    });
  }
  return found;
}

/**
 * FR-007: nothing reaches past the viewport's sides unless something inside
 * the page clips or scrolls it. Only the outermost offender is reported: its
 * children are past the edge because it is.
 */
export function pastEdge(m: Measurement): RawFinding[] {
  const offending = new Set<number>();
  const found: RawFinding[] = [];
  for (const el of m.elements) {
    if (el.ignored || el.clippedX) continue;
    const over = right(el.box) - m.viewport.width;
    const under = -el.box.x;
    if (over <= TOLERANCE && under <= TOLERANCE) continue;
    offending.add(el.i);
    let parentOffends = false;
    for (let at = el.parent; at !== -1; at = m.elements[at].parent) {
      if (offending.has(at)) {
        parentOffends = true;
        break;
      }
    }
    if (parentOffends) continue;
    found.push({
      rule: "past-edge",
      el: el.i,
      detail:
        over > TOLERANCE
          ? `reaches ${Math.round(over)}px past the right edge`
          : `starts ${Math.round(under)}px before the left edge`,
    });
  }
  return found;
}

/**
 * FR-008: no text is cut short, by its own overflow or by a hiding ancestor,
 * unless the whole text is available as a title or accessible name.
 *
 * Text cut by an ancestor is reported once per ancestor: one unbreakable word
 * widens a whole form, and every label in it is then cut by the same card.
 * The finding names the ancestor and, as `other`, the widest text it cuts.
 */
export function clippedText(m: Measurement): RawFinding[] {
  const found: RawFinding[] = [];
  const byOwner = new Map<number, MeasuredElement[]>();
  for (const el of m.elements) {
    if (!el.text || el.text.full) continue;
    if (el.text.clips && el.text.overflows) {
      found.push({
        rule: "clipped-text",
        el: el.i,
        detail:
          "its text is cut off by its own overflow, with no title or accessible name holding the rest",
      });
      continue;
    }
    if (el.hiddenClip === null) continue;
    const cutX =
      el.box.x < el.hiddenClip.x - TOLERANCE ||
      right(el.box) > right(el.hiddenClip) + TOLERANCE;
    if (cutX) {
      byOwner.set(el.hiddenBy, [...(byOwner.get(el.hiddenBy) ?? []), el]);
    }
  }
  for (const [owner, cut] of byOwner) {
    const widest = cut.reduce((a, b) => (b.box.width > a.box.width ? b : a));
    const clip = widest.hiddenClip as Box;
    const lost = Math.round(
      Math.max(right(widest.box) - right(clip), clip.x - widest.box.x),
    );
    found.push(
      owner === -1
        ? {
            rule: "clipped-text",
            el: widest.i,
            detail: `its text runs past an ancestor that hides overflow (${lost}px cut)`,
          }
        : {
            rule: "clipped-text",
            el: owner,
            other: widest.i,
            detail: `hides the overflow of ${cut.length} text element(s) running past its edge; the widest loses ${lost}px`,
          },
    );
  }
  return found;
}

const interactiveTargets = (m: Measurement) =>
  m.elements.filter(
    (el) =>
      el.interactive &&
      el.vis !== null &&
      el.vis.width > TOLERANCE &&
      el.vis.height > TOLERANCE,
  );

const FIELDS = new Set(["input", "textarea", "select"]);

const inside = (inner: Box, outer: Box) =>
  inner.x >= outer.x - TOLERANCE &&
  inner.y >= outer.y - TOLERANCE &&
  right(inner) <= right(outer) + TOLERANCE &&
  bottom(inner) <= bottom(outer) + TOLERANCE;

/** A button drawn inside a text field (show password, clear) is part of it. */
function adornment(one: MeasuredElement, two: MeasuredElement): boolean {
  const field = FIELDS.has(one.tag) ? one : FIELDS.has(two.tag) ? two : null;
  if (!field) return false;
  const other = field === one ? two : one;
  if (FIELDS.has(other.tag)) return false;
  return inside(other.vis as Box, field.vis as Box);
}

/**
 * FR-009: no two controls cover each other. Controls in different pinned
 * layers (a sticky header over content) are expected to, at some scroll
 * position; a control nested in another is part of it, and so is a button
 * drawn inside a text field.
 */
/** Where an element is: its line boxes if it wraps, else its box. */
function areas(el: MeasuredElement): Box[] {
  const vis = el.vis as Box;
  if (!el.lines) return [vis];
  return el.lines
    .map((line) => intersection(line, vis))
    .filter((box): box is Box => box !== null);
}

function largestShared(a: Box[], b: Box[]): Box | null {
  let best: Box | null = null;
  for (const one of a) {
    for (const two of b) {
      const shared = intersection(one, two);
      if (
        shared &&
        (!best || shared.width * shared.height > best.width * best.height)
      ) {
        best = shared;
      }
    }
  }
  return best;
}

export function overlap(m: Measurement): RawFinding[] {
  const targets = interactiveTargets(m).filter((el) => !el.ignored);
  const found: RawFinding[] = [];
  for (let a = 0; a < targets.length; a += 1) {
    for (let b = a + 1; b < targets.length; b += 1) {
      const one = targets[a];
      const two = targets[b];
      if (one.pinnedRoot !== two.pinnedRoot) continue;
      const shared = largestShared(areas(one), areas(two));
      if (!shared || shared.width <= TOLERANCE || shared.height <= TOLERANCE) {
        continue;
      }
      if (
        isAncestor(m.elements, one.i, two.i) ||
        isAncestor(m.elements, two.i, one.i) ||
        adornment(one, two)
      ) {
        continue;
      }
      found.push({
        rule: "overlap",
        el: one.i,
        other: two.i,
        detail: `the two controls share ${Math.round(shared.width)}×${Math.round(shared.height)}px`,
      });
    }
  }
  return found;
}

function circleMeetsBox(cx: number, cy: number, r: number, box: Box): boolean {
  const nx = Math.max(box.x, Math.min(cx, right(box)));
  const ny = Math.max(box.y, Math.min(cy, bottom(box)));
  return (nx - cx) ** 2 + (ny - cy) ** 2 < r ** 2;
}

/**
 * FR-010: controls are at least 24×24, or spaced so a 24px circle on each
 * meets no other control (WCAG 2.5.8's spacing exception). Links inside
 * running text are exempt, as WCAG exempts them.
 */
export function tapSize(m: Measurement): RawFinding[] {
  const targets = interactiveTargets(m);
  const small = (el: MeasuredElement) =>
    el.box.width < MIN_TARGET - 0.5 || el.box.height < MIN_TARGET - 0.5;
  const found: RawFinding[] = [];
  for (const el of targets) {
    if (el.inlineLink || !small(el)) continue;
    const cx = el.box.x + el.box.width / 2;
    const cy = el.box.y + el.box.height / 2;
    const crowded = targets.some((other) => {
      if (other === el || other.pinnedRoot !== el.pinnedRoot) return false;
      if (isAncestor(m.elements, other.i, el.i)) return false;
      if (isAncestor(m.elements, el.i, other.i)) return false;
      if (small(other) && !other.inlineLink) {
        const ox = other.box.x + other.box.width / 2;
        const oy = other.box.y + other.box.height / 2;
        return (ox - cx) ** 2 + (oy - cy) ** 2 < MIN_TARGET ** 2;
      }
      return circleMeetsBox(cx, cy, MIN_TARGET / 2, other.box);
    });
    if (crowded) {
      found.push({
        rule: "tap-size",
        el: el.i,
        detail: `${Math.round(el.box.width)}×${Math.round(el.box.height)}px, under 24×24 and too close to another control`,
      });
    }
  }
  return found;
}

/** FR-012 (part): at very wide screens the page keeps its maximum width. */
export function pageCap(m: Measurement): RawFinding[] {
  if (m.pageMax === null) return [];
  const cap = m.pageMax;
  return m.mainChildren
    .map((i) => m.elements[i])
    .filter((el) => el.box.width > cap + TOLERANCE)
    .map((el) => ({
      rule: "page-cap" as const,
      el: el.i,
      detail: `${Math.round(el.box.width)}px wide, over the page's ${cap}px maximum`,
    }));
}

/**
 * FR-011: where a page lands, the heading it landed on is not under a bar
 * pinned to the top of the viewport. `bars` are pinned elements' viewport
 * boxes; only short bars at the top count (a sticky sidebar is full height).
 */
export function underPinnedChrome(
  heading: Box,
  bars: Box[],
  viewportHeight: number,
): string | null {
  let cover = 0;
  for (const bar of bars) {
    if (bar.y > TOLERANCE || bar.height >= viewportHeight * 0.4) continue;
    const sideways =
      Math.min(right(bar), right(heading)) - Math.max(bar.x, heading.x);
    if (sideways <= 0) continue;
    cover = Math.max(cover, bottom(bar));
  }
  const hidden = cover - heading.y;
  return hidden > TOLERANCE
    ? `${Math.round(hidden)}px of it is under pinned chrome (${Math.round(cover)}px tall)`
    : null;
}

export const DOM_RULES = {
  "sideways-scroll": sidewaysScroll,
  "past-edge": pastEdge,
  "clipped-text": clippedText,
  overlap,
  "tap-size": tapSize,
  "page-cap": pageCap,
} as const;
