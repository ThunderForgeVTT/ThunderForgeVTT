import assert from "node:assert/strict";
import { test } from "node:test";
import { judgeKnown } from "./known.ts";
import type { Finding, KnownProblem, ScreenLabel } from "./types.ts";

const screen = (width: number, route = "/admin"): ScreenLabel => ({
  route,
  width,
  theme: "light",
  content: "ordinary",
  role: "operator",
});

const finding = (
  width: number,
  selector = '[data-testid="badge"]',
): Finding => ({
  rule: "a11y",
  selector,
  detail: "color-contrast",
  screen: screen(width),
});

const entry = (extra: Partial<KnownProblem> = {}): KnownProblem => ({
  route: "/admin",
  rule: "a11y",
  selector: '[data-testid="badge"]',
  reason: "emerald badge contrast, fixed with the badge move",
  ...extra,
});

test("a recorded problem is known, an unrecorded one is not", () => {
  const result = judgeKnown(
    [finding(390), finding(390, "#other")],
    [entry()],
    [screen(390)],
  );
  assert.equal(result.matched.length, 1);
  assert.deepEqual(
    result.unknown.map((f) => f.selector),
    ["#other"],
  );
  assert.equal(result.stale.length, 0);
});

test("narrowing fields restrict the match", () => {
  const result = judgeKnown(
    [finding(1440)],
    [entry({ width: 390 })],
    [screen(1440)],
  );
  assert.equal(result.unknown.length, 1);
});

test("an entry nothing matched, on a screen the run covered, is stale", () => {
  const result = judgeKnown([], [entry()], [screen(390)]);
  assert.equal(result.stale.length, 1);
});

test("an entry for screens the run did not cover is not stale", () => {
  const result = judgeKnown([], [entry()], [screen(390, "/settings")]);
  assert.equal(result.stale.length, 0);
});

test("an entry without a reason is reported", () => {
  const result = judgeKnown([], [entry({ reason: " " })], []);
  assert.equal(result.unreasoned.length, 1);
});

test("an entry may name every row of a list at once", () => {
  const rows = [3, 17, 50].map((n) =>
    finding(
      390,
      `[data-testid="invitation-list"] > li:nth-of-type(${n}) > span`,
    ),
  );
  const result = judgeKnown(
    rows,
    [
      entry({
        selector: '[data-testid="invitation-list"] > li:nth-of-type(n) > span',
      }),
    ],
    [screen(390)],
  );
  assert.equal(result.unknown.length, 0);
});

test("an entry may wildcard a generated id", () => {
  const result = judgeKnown(
    [
      finding(
        390,
        '[data-testid="legal-enquiry-0190aaaa-0000-7000-8000-000000000001"] > span',
      ),
    ],
    [entry({ selector: '[data-testid="legal-enquiry-*"] > span' })],
    [screen(390)],
  );
  assert.equal(result.unknown.length, 0);
});

test("a row pattern does not match a different element", () => {
  const result = judgeKnown(
    [finding(390, '[data-testid="invitation-list"] > li:nth-of-type(3) > div')],
    [
      entry({
        selector: '[data-testid="invitation-list"] > li:nth-of-type(n) > span',
      }),
    ],
    [screen(390)],
  );
  assert.equal(result.unknown.length, 1);
});

test("an entry may name several routes that render the same page", () => {
  const f = (route: string) => ({
    ...finding(390, '[data-testid="scene-row-1"] > td'),
    screen: { ...screen(390), route },
  });
  const result = judgeKnown(
    [f("/world/:id"), f("/world/:id/staging")],
    [
      entry({
        route: ["/world/:id", "/world/:id/staging"],
        selector: '[data-testid="scene-row-1"] > td',
      }),
    ],
    [screen(390)],
  );
  assert.equal(result.unknown.length, 0);
});

test("nth-child(n) in an entry stands for any child position", () => {
  const result = judgeKnown(
    [finding(390, 'div[data-testid="lore-tree"] > ul > li:nth-child(4) > a')],
    [
      entry({
        selector: 'div[data-testid="lore-tree"] > ul > li:nth-child(n) > a',
      }),
    ],
    [screen(390)],
  );
  assert.equal(result.unknown.length, 0);
});
