import assert from "node:assert/strict";
import test from "node:test";
import { stressName, stressText } from "./content.ts";

test("stress names are long, deterministic, and some are one unbroken word", () => {
  const names = Array.from({ length: 30 }, (_, i) => stressName(`n.${i}`));
  assert.ok(names.every((n) => n.length >= 80));
  assert.deepEqual(
    names,
    Array.from({ length: 30 }, (_, i) => stressName(`n.${i}`)),
  );
  assert.ok(names.some((n) => !n.includes(" ")));
  assert.ok(names.some((n) => n.includes(" ")));
});

test("stress text carries a 200-character token", () => {
  assert.match(stressText("t"), /\S{200}/);
});
