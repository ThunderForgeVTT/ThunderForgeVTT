import { describe, expect, it } from "vitest";
import { leaveOutLabel, leaveOutMode, negationIn } from "./promptGuidance";

describe("negationIn (spec 116 FR-007)", () => {
  it("finds a whole-word no, not or without, in any case", () => {
    expect(negationIn("a dwarf, no beard")).toBe("no");
    expect(negationIn("NOT smiling")).toBe("not");
    expect(negationIn("a knight without a helmet")).toBe("without");
    expect(negationIn("a cat. No hat!")).toBe("no");
  });

  it("does not trip on words that only contain them", () => {
    expect(negationIn("nothing in the knot of the noble's notebook")).toBe(
      null,
    );
    expect(negationIn("a nova over the snow")).toBe(null);
    expect(negationIn("")).toBe(null);
  });
});

describe("leaveOutMode (spec 116 FR-005, FR-006, FR-010)", () => {
  it("offers the field only when it can be used, with a note when unknown", () => {
    expect(leaveOutMode("HONOURED")).toBe("field");
    expect(leaveOutMode("UNKNOWN")).toBe("field-may-be-ignored");
    expect(leaveOutMode("IGNORED")).toBe("tips");
    expect(leaveOutMode(null)).toBe("field");
    expect(leaveOutMode(undefined)).toBe("field");
  });
});

describe("leaveOutLabel (spec 116 FR-003)", () => {
  it("names what a generator said, and nothing before its first hello", () => {
    expect(leaveOutLabel("HONOURED")).toBe("Leave out: used");
    expect(leaveOutLabel("IGNORED")).toBe("Leave out: not used");
    expect(leaveOutLabel("UNKNOWN")).toBe("Leave out: not reported");
    expect(leaveOutLabel(null)).toBe(null);
  });
});
