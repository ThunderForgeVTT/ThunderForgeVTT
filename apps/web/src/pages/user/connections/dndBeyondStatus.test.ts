import { describe, expect, it } from "vitest";
import { dndBeyondStatus } from "./DndBeyondSection";

const session = {
  savedAt: "2026-12-18T10:00:00Z",
  lastUsedAt: null,
  refusedAt: null,
  hint: "••••WXYZ",
};

describe("dndBeyondStatus (spec 118 US9)", () => {
  it("is checking while loading, and needs attention when it could not load", () => {
    expect(dndBeyondStatus(null, null)).toBeNull();
    expect(dndBeyondStatus(null, "boom")?.state).toBe("attention");
  });

  it("is not set without a username, and leads to the username", () => {
    const s = dndBeyondStatus(
      { username: null, session: null, canStoreSession: true },
      null,
    );
    expect(s?.state).toBe("not_set");
    expect(s?.action.target).toBe("dndbeyond-username");
  });

  it("needs attention when D&D Beyond refused the saved sign-in (US9/AC3)", () => {
    const s = dndBeyondStatus(
      {
        username: "birdie",
        session: { ...session, refusedAt: "2026-12-18T11:00:00Z" },
        canStoreSession: true,
      },
      null,
    );
    expect(s?.state).toBe("attention");
    expect(s?.action).toEqual({
      label: "Replace the sign-in",
      target: "dndbeyond-session",
    });
  });

  it("is connected with a username, and never carries the sign-in itself", () => {
    const s = dndBeyondStatus(
      { username: "birdie", session, canStoreSession: true },
      null,
    );
    expect(s?.state).toBe("connected");
    expect(JSON.stringify(s)).not.toContain("WXYZ");
  });
});
