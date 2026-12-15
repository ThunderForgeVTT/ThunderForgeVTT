import { describe, expect, it } from "vitest";
import { assistantWriteKind } from "../assistantWrites";

describe("assistantWriteKind (spec 107)", () => {
  it("reads the kind from an object payload", () => {
    expect(
      assistantWriteKind({
        eventCode: 45,
        tokenEvent: { kind: "lore_entry", contentId: "x", client: "Claude" },
      }),
    ).toBe("lore_entry");
  });
  it("reads the kind from a JSON payload", () => {
    expect(
      assistantWriteKind({ event_code: 45, token_event: '{"kind":"item"}' }),
    ).toBe("item");
  });
  it("ignores other events and unreadable payloads", () => {
    expect(
      assistantWriteKind({ eventCode: 44, tokenEvent: { kind: "item" } }),
    ).toBeNull();
    expect(assistantWriteKind({ eventCode: 45, tokenEvent: "{" })).toBeNull();
    expect(assistantWriteKind({ eventCode: 45 })).toBeNull();
  });
});
