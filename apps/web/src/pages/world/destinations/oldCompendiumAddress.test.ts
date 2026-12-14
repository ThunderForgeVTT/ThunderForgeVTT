import { describe, expect, it } from "vitest";
import { compendiumDestination } from "./oldCompendiumAddress";

describe("compendiumDestination (spec 105 US6)", () => {
  it("sends a moved kind's old address to its page", () => {
    for (const tab of ["npcs", "items", "abilities", "books"]) {
      expect(compendiumDestination("/world/w1/compendium", `?tab=${tab}`)).toBe(
        `/world/w1/${tab}`,
      );
    }
    expect(compendiumDestination("/world/w1/compendium/", "?tab=items")).toBe(
      "/world/w1/items",
    );
  });

  it("opens the NPCs' page for the bare compendium address", () => {
    expect(compendiumDestination("/world/w1/compendium", "")).toBe(
      "/world/w1/npcs",
    );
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
