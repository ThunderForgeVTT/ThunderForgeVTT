import { describe, expect, it } from "vitest";
import {
  PASSAGE_LIMIT_MS,
  PASSAGE_TIMINGS,
  passageMotion,
  readPassage,
} from "../characterPassage";

/** Spec 120 FR-029: the passage's length, and reduced motion. */
describe("character passage", () => {
  it("stays within about two seconds in full motion", () => {
    const { outMs, holdMs, inMs } = PASSAGE_TIMINGS.full;
    expect(outMs + holdMs + inMs).toBeLessThanOrEqual(PASSAGE_LIMIT_MS);
  });

  it("has no fade to black with reduced motion, only a brief cross-fade", () => {
    expect(PASSAGE_TIMINGS.reduced.outMs).toBe(0);
    expect(PASSAGE_TIMINGS.reduced.holdMs).toBe(0);
    expect(PASSAGE_TIMINGS.reduced.inMs).toBeLessThanOrEqual(200);
  });

  it("follows the reduced-motion preference", () => {
    expect(passageMotion((q) => ({ matches: q.includes("reduce") }))).toBe(
      "reduced",
    );
    expect(passageMotion(() => ({ matches: false }))).toBe("full");
    expect(passageMotion(undefined)).toBe("reduced");
  });

  it("reads only a well-formed passage from router state", () => {
    expect(readPassage({ passage: { from: "A", to: "B" } })).toEqual({
      from: "A",
      to: "B",
    });
    expect(readPassage(null)).toBeNull();
    expect(readPassage({ passage: { from: 1 } })).toBeNull();
    expect(readPassage({ other: true })).toBeNull();
  });
});
