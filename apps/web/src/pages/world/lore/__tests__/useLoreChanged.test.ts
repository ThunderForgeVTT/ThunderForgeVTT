import { describe, expect, it } from "vitest";
import {
  LORE_CHANGED_EVENT_CODE,
  loreNudgeOf,
  nudgeMatches,
} from "@/pages/world/lore/useLoreChanged";
import type { LoreNudge } from "@/pages/world/lore/useLoreChanged";

const event = (tokenEvent: unknown, code = LORE_CHANGED_EVENT_CODE) => ({
  eventCode: code,
  tokenEvent,
});

describe("lore nudges (spec 113)", () => {
  it("reads each scope, as an object or as JSON text", () => {
    expect(
      loreNudgeOf(event({ scope: "entry", loreEntryId: "a", gmOnly: false })),
    ).toEqual({ scope: "entry", loreEntryId: "a" });
    expect(
      loreNudgeOf(
        event(
          JSON.stringify({ scope: "relationship", loreEntryIds: ["a", "b"] }),
        ),
      ),
    ).toEqual({ scope: "relationship", loreEntryIds: ["a", "b"] });
    expect(loreNudgeOf(event({ scope: "world", gmOnly: true }))).toEqual({
      scope: "world",
    });
  });

  it("ignores other events and unreadable payloads", () => {
    expect(
      loreNudgeOf(event({ scope: "entry", loreEntryId: "a" }, 44)),
    ).toBeNull();
    expect(loreNudgeOf(event("{not json"))).toBeNull();
    expect(loreNudgeOf(event({ scope: "entry" }))).toBeNull();
  });

  it("matches a page's own entry, its relationships, or anything", () => {
    const own = { scope: "entry", loreEntryId: "a" } as const;
    const other = { scope: "entry", loreEntryId: "b" } as const;
    const rel: LoreNudge = { scope: "relationship", loreEntryIds: ["b", "a"] };
    expect(nudgeMatches(own, { entryId: "a" })).toBe(true);
    expect(nudgeMatches(other, { entryId: "a" })).toBe(false);
    expect(nudgeMatches(rel, { entryId: "a" })).toBe(false);
    expect(nudgeMatches(rel, { entryId: "a", relationships: true })).toBe(true);
    expect(nudgeMatches({ scope: "world" }, { entryId: "a" })).toBe(false);
    expect(nudgeMatches(other, "any")).toBe(true);
  });
});
