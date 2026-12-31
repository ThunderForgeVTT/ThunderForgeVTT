import { describe, expect, it } from "vitest";
import { compendiumDestination } from "./oldCompendiumAddress";

describe("compendiumDestination (spec 105 US6)", () => {
  it("sends a moved kind's old address to its page", () => {
    for (const tab of ["actors", "items", "abilities", "books"]) {
      expect(compendiumDestination("/world/w1/compendium", `?tab=${tab}`)).toBe(
        `/world/w1/${tab}`,
      );
    }
    expect(compendiumDestination("/world/w1/compendium/", "?tab=items")).toBe(
      "/world/w1/items",
    );
  });

  it("opens Actors on the NPCs for the NPCs' old address and the bare one", () => {
    for (const search of ["", "?tab=npcs"]) {
      expect(compendiumDestination("/world/w1/compendium", search)).toBe(
        "/world/w1/actors?show=npcs",
      );
    }
  });

  it("leaves a word that is no kind alone", () => {
    expect(
      compendiumDestination("/world/w1/compendium", "?tab=constructor"),
    ).toBeNull();
  });

  it("leaves the tabs still on the home, and other addresses, alone", () => {
    expect(
      compendiumDestination("/world/w1/compendium", "?tab=lore"),
    ).toBeNull();
    expect(
      compendiumDestination("/world/w1/compendium", "?tab=brought"),
    ).toBeNull();
    expect(compendiumDestination("/world/w1/items", "?tab=items")).toBeNull();
    expect(
      compendiumDestination("/world/w1/compendium/item/new", "?tab=items"),
    ).toBeNull();
  });
});
