import assert from "node:assert/strict";
import { test } from "node:test";
import {
  clippedText,
  overlap,
  pageCap,
  pastEdge,
  sidewaysScroll,
  tapSize,
  underPinnedChrome,
} from "./rules.ts";
import type { Box, MeasuredElement, Measurement } from "./types.ts";

const box = (x: number, y: number, width: number, height: number): Box => ({
  x,
  y,
  width,
  height,
});

function el(
  i: number,
  b: Box,
  extra: Partial<MeasuredElement> = {},
): MeasuredElement {
  return {
    i,
    parent: -1,
    tag: "div",
    box: b,
    vis: b,
    clippedX: false,
    hiddenClip: null,
    hiddenBy: -1,
    pinnedRoot: -1,
    interactive: false,
    inlineLink: false,
    ignored: false,
    ...extra,
  };
}

const measurement = (
  elements: MeasuredElement[],
  extra: Partial<Measurement> = {},
): Measurement => ({
  viewport: { width: 390, height: 844 },
  scrollWidth: 390,
  elements,
  pageMax: null,
  mainChildren: [],
  ...extra,
});

test("sideways scroll: a page wider than the viewport fails, one pixel does not", () => {
  assert.equal(sidewaysScroll(measurement([], { scrollWidth: 391 })).length, 0);
  const [finding] = sidewaysScroll(measurement([], { scrollWidth: 1252 }));
  assert.equal(finding.rule, "sideways-scroll");
  assert.match(finding.detail, /1252px wide in a 390px viewport/);
});

test("sideways scroll: a box that scrolls sideways only because it scrolls down fails, named", () => {
  // A rail with `overflow-y: auto` scrolls sideways too (CSS turns its
  // `overflow-x: visible` into `auto`), so a label too long for it hides
  // behind a sideways scroll nobody asked for (spec 104 SC-003).
  const m = measurement([
    el(0, box(32, 200, 224, 500), { strayScrollX: 24 }),
    el(1, box(0, 0, 390, 40), { strayScrollX: 1 }),
    el(2, box(0, 300, 390, 200)),
    el(3, box(0, 600, 390, 200), { strayScrollX: 300, ignored: true }),
  ]);
  const found = sidewaysScroll(m);
  assert.deepEqual(
    found.map((f) => f.el),
    [0],
  );
  assert.equal(found[0].rule, "sideways-scroll");
  assert.match(found[0].detail, /scrolls sideways by 24px/);
});

test("past edge: the outermost offender is reported, its children are not", () => {
  const m = measurement([
    el(0, box(0, 0, 2000, 10)),
    el(1, box(0, 0, 1800, 10), { parent: 0 }),
    el(2, box(0, 20, 300, 10)),
  ]);
  const found = pastEdge(m);
  assert.deepEqual(
    found.map((f) => f.el),
    [0],
  );
  assert.match(found[0].detail, /1610px past the right edge/);
});

test("past edge: inside a scroll container is not an overflow", () => {
  const m = measurement([el(0, box(0, 0, 2000, 10), { clippedX: true })]);
  assert.equal(pastEdge(m).length, 0);
});

test("past edge: ignored elements (the board) are not checked", () => {
  const m = measurement([el(0, box(-50, 0, 2000, 10), { ignored: true })]);
  assert.equal(pastEdge(m).length, 0);
});

test("clipped text: an ellipsis without the full text fails; with a title it passes", () => {
  const cut = el(0, box(0, 0, 100, 20), {
    text: { clips: true, overflows: true, full: false },
  });
  const titled = el(1, box(0, 30, 100, 20), {
    text: { clips: true, overflows: true, full: true },
  });
  const fits = el(2, box(0, 60, 100, 20), {
    text: { clips: true, overflows: false, full: false },
  });
  assert.deepEqual(
    clippedText(measurement([cut, titled, fits])).map((f) => f.el),
    [0],
  );
});

test("clipped text: text running past a hiding ancestor fails, once per ancestor", () => {
  const cut = { clips: false, overflows: false, full: false };
  const m = measurement([
    el(0, box(0, 0, 200, 200)),
    el(1, box(0, 0, 300, 20), {
      parent: 0,
      hiddenBy: 0,
      hiddenClip: box(0, -1e9, 200, 2e9),
      text: cut,
    }),
    el(2, box(0, 30, 520, 20), {
      parent: 0,
      hiddenBy: 0,
      hiddenClip: box(0, -1e9, 200, 2e9),
      text: cut,
    }),
    el(3, box(0, 60, 100, 20), {
      parent: 0,
      hiddenBy: 0,
      hiddenClip: box(0, -1e9, 200, 2e9),
      text: cut,
    }),
  ]);
  const found = clippedText(m);
  assert.equal(found.length, 1);
  assert.deepEqual([found[0].el, found[0].other], [0, 2]);
  assert.match(found[0].detail, /2 text element\(s\).*widest loses 320px/);
});

test("overlap: two controls sharing space fail", () => {
  const m = measurement([
    el(0, box(0, 0, 100, 40), { interactive: true }),
    el(1, box(80, 10, 100, 40), { interactive: true }),
    el(2, box(0, 100, 100, 40), { interactive: true }),
  ]);
  const found = overlap(m);
  assert.equal(found.length, 1);
  assert.deepEqual([found[0].el, found[0].other], [0, 1]);
});

test("overlap: a wrapped link is its lines, not the box around them", () => {
  // A long link runs from the middle of line one to the start of line two;
  // the next link follows it on line two. Their bounding boxes overlap,
  // their lines do not.
  const wrapped = box(0, 0, 300, 40);
  const lines = [box(100, 0, 200, 20), box(0, 20, 120, 20)];
  const m = measurement([
    el(0, wrapped, { interactive: true, lines }),
    el(1, box(130, 20, 40, 20), { interactive: true }),
  ]);
  assert.equal(overlap(m).length, 0);
  const onTop = measurement([
    el(0, wrapped, { interactive: true, lines }),
    el(1, box(20, 20, 40, 20), { interactive: true }),
  ]);
  assert.equal(overlap(onTop).length, 1);
});

test("overlap: a sticky header over content is expected", () => {
  const m = measurement([
    el(0, box(0, 0, 390, 56)),
    el(1, box(10, 10, 40, 40), { interactive: true, parent: 0, pinnedRoot: 0 }),
    el(2, box(0, 0, 100, 40), { interactive: true }),
  ]);
  assert.equal(overlap(m).length, 0);
});

test("overlap: two controls in the same sticky header still fail", () => {
  const m = measurement([
    el(0, box(0, 0, 390, 56)),
    el(1, box(10, 10, 40, 40), { interactive: true, parent: 0, pinnedRoot: 0 }),
    el(2, box(30, 10, 40, 40), { interactive: true, parent: 0, pinnedRoot: 0 }),
  ]);
  assert.equal(overlap(m).length, 1);
});

test("overlap: a control nested in another is part of it", () => {
  const m = measurement([
    el(0, box(0, 0, 200, 40), { interactive: true }),
    el(1, box(10, 5, 30, 30), { interactive: true, parent: 0 }),
  ]);
  assert.equal(overlap(m).length, 0);
});

test("overlap: a button drawn inside a text field is part of it", () => {
  const m = measurement([
    el(0, box(0, 0, 300, 40), { interactive: true, tag: "input" }),
    el(1, box(250, 6, 44, 28), { interactive: true, tag: "button" }),
  ]);
  assert.equal(overlap(m).length, 0);
});

test("overlap: a button half over a text field still fails", () => {
  const m = measurement([
    el(0, box(0, 0, 300, 40), { interactive: true, tag: "input" }),
    el(1, box(280, 6, 44, 28), { interactive: true, tag: "button" }),
  ]);
  assert.equal(overlap(m).length, 1);
});

test("overlap: controls scrolled out of their container are not visible", () => {
  const m = measurement([
    el(0, box(0, 0, 100, 40), { interactive: true }),
    el(1, box(50, 0, 100, 40), { interactive: true, vis: null }),
  ]);
  assert.equal(overlap(m).length, 0);
});

test("tap size: a 16px control beside another fails", () => {
  const m = measurement([
    el(0, box(0, 0, 16, 16), { interactive: true }),
    el(1, box(18, 0, 40, 40), { interactive: true }),
  ]);
  assert.deepEqual(
    tapSize(m).map((f) => f.el),
    [0],
  );
});

test("tap size: a 16px control with room around it passes (WCAG spacing exception)", () => {
  const m = measurement([
    el(0, box(0, 0, 16, 16), { interactive: true }),
    el(1, box(60, 0, 40, 40), { interactive: true }),
  ]);
  assert.equal(tapSize(m).length, 0);
});

test("tap size: two small controls closer than 24px centre to centre fail", () => {
  const m = measurement([
    el(0, box(0, 0, 16, 16), { interactive: true }),
    el(1, box(20, 0, 16, 16), { interactive: true }),
  ]);
  assert.equal(tapSize(m).length, 2);
});

test("tap size: a link in running text is exempt", () => {
  const m = measurement([
    el(0, box(0, 0, 40, 16), { interactive: true, inlineLink: true }),
    el(1, box(42, 0, 40, 40), { interactive: true }),
  ]);
  assert.equal(tapSize(m).length, 0);
});

test("page cap: content wider than the page's maximum fails", () => {
  const m = measurement(
    [el(0, box(0, 0, 2600, 10)), el(1, box(0, 0, 2000, 10))],
    {
      pageMax: 2400,
      mainChildren: [0, 1],
    },
  );
  assert.deepEqual(
    pageCap(m).map((f) => f.el),
    [0],
  );
});

test("pinned chrome: a heading under a 56px header fails; below it passes", () => {
  const header = box(0, 0, 390, 56);
  assert.match(
    underPinnedChrome(box(16, 20, 300, 30), [header], 844) ?? "",
    /36px of it is under pinned chrome/,
  );
  assert.equal(underPinnedChrome(box(16, 60, 300, 30), [header], 844), null);
});

test("pinned chrome: a full-height sticky sidebar is not a bar", () => {
  const rail = box(0, 0, 240, 900);
  assert.equal(underPinnedChrome(box(260, 0, 300, 30), [rail], 900), null);
  assert.equal(underPinnedChrome(box(16, 0, 200, 30), [rail], 900), null);
});

test("pinned chrome: a bar beside the heading does not cover it", () => {
  assert.equal(
    underPinnedChrome(box(300, 10, 100, 30), [box(0, 0, 200, 56)], 844),
    null,
  );
});
