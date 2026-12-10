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
