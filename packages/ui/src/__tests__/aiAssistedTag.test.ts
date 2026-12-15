import { describe, expect, it } from "vitest";
import { aiAssistedLabel } from "../ai-assisted-label";

const base = {
  client: "Claude",
  editedBy: [],
  firstAt: "2026-12-14T10:00:00Z",
};

describe("aiAssistedLabel (spec 107 FR-013)", () => {
  it("names the client and whom it wrote for", () => {
    expect(
      aiAssistedLabel({
        ...base,
        assistedFor: { id: "a", displayName: "Mira" },
      }),
    ).toBe("AI-assisted, via Claude, for Mira");
  });
  it("names the latest client when another has written since", () => {
    expect(aiAssistedLabel({ ...base, lastClient: "Other" })).toBe(
      "AI-assisted, via Other",
    );
  });
  it("names the latest editor once a person has edited it", () => {
    expect(
      aiAssistedLabel({
        ...base,
        assistedFor: { id: "a", displayName: "Mira" },
        editedBy: [
          { id: "a", displayName: "Mira" },
          { id: "b", displayName: "Tobin" },
        ],
      }),
    ).toBe("AI-assisted, edited by Tobin");
  });
});
