import { describe, expect, it } from "vitest";
import {
  draftFor,
  draftOf,
  isChanged,
  suggestionsFor,
  valueOf,
} from "../affiliation";

const lore = [
  { id: "1", title: "Harrowmere" },
  { id: "2", title: "Old Harrow" },
  { id: "3", title: "Fen" },
  { id: "4", title: "Fen" },
];

describe("a home town or faction being typed (spec 132)", () => {
  it("links to the one entry of that title, whatever its case", () => {
    expect(draftFor(" harrowmere ", lore).loreEntryId).toBe("1");
    expect(draftFor("Harrow", lore).loreEntryId).toBeNull();
  });

  it("does not guess between two entries of one title", () => {
    expect(draftFor("Fen", lore)).toEqual({ text: "Fen", loreEntryId: null });
  });

  it("offers titles that start with the text before those that hold it", () => {
    expect(suggestionsFor("harrow", lore).map((e) => e.id)).toEqual(["1", "2"]);
  });

  it("sends the entry, the text, or nothing", () => {
    expect(valueOf({ text: "Fen", loreEntryId: "3" })).toEqual({
      loreEntryId: "3",
    });
    expect(valueOf({ text: "  The Low Road ", loreEntryId: null })).toEqual({
      text: "The Low Road",
    });
    expect(valueOf({ text: "  ", loreEntryId: null })).toBeNull();
  });

  it("knows a change from none", () => {
    const linked = { text: "Fen", loreEntryId: "3", loreSlug: "fen" };
    expect(isChanged(draftOf(linked), linked)).toBe(false);
    expect(isChanged({ text: "Fen", loreEntryId: null }, linked)).toBe(true);
    expect(isChanged(draftOf(null), null)).toBe(false);
    expect(isChanged({ text: "Fen", loreEntryId: null }, null)).toBe(true);
  });
});
