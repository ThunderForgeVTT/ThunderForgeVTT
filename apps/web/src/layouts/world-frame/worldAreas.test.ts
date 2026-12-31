import { describe, expect, it } from "vitest";
import { areaForPath, worldAreas } from "./worldAreas";

const W = "w1";
const ids = (input: Partial<Parameters<typeof worldAreas>[0]>) =>
  worldAreas({
    worldId: W,
    isGm: false,
    managesContent: false,
    abilitiesLabel: "Spells",
    ...input,
  }).map((area) => area.id);

describe("worldAreas", () => {
  it("gives a Game Master every area, with the admin ones grouped", () => {
    const areas = worldAreas({
      worldId: W,
      isGm: true,
      managesContent: true,
      abilitiesLabel: "Spells",
    });
    expect(areas.map((a) => a.id)).toEqual([
      "overview",
      "scenes",
      "players",
      "actors",
      "lore",
      "objectives",
      "items",
      "books",
      "abilities",
      "brought",
      "rules",
      "settings",
      "connections",
    ]);
    expect(areas.filter((a) => a.group === "admin").map((a) => a.id)).toEqual([
      "brought",
      "rules",
      "settings",
      "connections",
    ]);
  });

  it("never offers a player the settings unless they asked for them", () => {
    expect(ids({})).not.toContain("settings");
    expect(ids({})).not.toContain("brought");
    expect(ids({ playerAskedForSettings: true })).toContain("settings");
  });

  // Spec 123 US3: the world's Connections page is the Game Master's only.
  it("never offers a player the world's connections", () => {
    expect(ids({})).not.toContain("connections");
    expect(ids({ managesContent: true })).not.toContain("connections");
    expect(ids({ playerAskedForSettings: true })).not.toContain("connections");
  });

  // Spec 125 T034: while sharing generators is on, every member may see
  // what is shared with the world there.
  it("offers a player the world's connections while sharing is open", () => {
    const areas = worldAreas({
      worldId: W,
      isGm: false,
      managesContent: false,
      abilitiesLabel: "Spells",
      sharingOpen: true,
    });
    const connections = areas.find((a) => a.id === "connections");
    expect(connections?.href).toBe("/world/w1/settings/connections");
    expect(connections?.navTestId).toBe("world-nav-connections");
    expect(connections?.group).toBeUndefined();
    expect(ids({ isGm: true, sharingOpen: true })).toContain("connections");
  });

  it("keeps the adopt queue for a Trusted Player who manages content", () => {
    expect(ids({ managesContent: true })).toContain("brought");
  });

  it("names abilities in the system's word", () => {
    const abilities = worldAreas({
      worldId: W,
      isGm: false,
      managesContent: false,
      abilitiesLabel: "Powers",
    }).find((a) => a.id === "abilities");
    expect(abilities?.label).toBe("Powers");
  });

  it("keeps every area at the address it had", () => {
    const hrefs = Object.fromEntries(
      worldAreas({
        worldId: W,
        isGm: true,
        managesContent: true,
        abilitiesLabel: "Spells",
      }).map((a) => [a.id, a.href]),
    );
    expect(hrefs.overview).toBe("/world/w1");
    expect(hrefs.lore).toBe("/world/w1/compendium?tab=lore");
    expect(hrefs.settings).toBe("/world/w1/settings/system");
    expect(hrefs.connections).toBe("/world/w1/settings/connections");
  });
});

describe("areaForPath", () => {
  it.each([
    ["/world/w1/lore/abc/view", "lore"],
    ["/world/w1/lore/abc/edit", "lore"],
    ["/world/w1/item/i/view", "items"],
    ["/world/w1/ability/a/view", "abilities"],
    ["/world/w1/scenes/s1", "scenes"],
    ["/world/w1/compendium/npc/new", "actors"],
    ["/world/w1/actors", "actors"],
    ["/world/w1/npcs", "actors"],
    ["/world/w1/compendium/item/i/edit", "items"],
    ["/world/w1/actor-select", "players"],
    ["/world/w1/objectives/o1", "objectives"],
  ])("marks %s as %s", (path, area) => {
    expect(areaForPath(W, path)).toBe(area);
  });

  it.each([
    "/world/w1",
    "/world/w1/scenes",
    "/world/w1/actor/x/view",
    "/world/w2/lore/abc/view",
    "/worlds",
  ])("leaves %s to the page or the stream", (path) => {
    expect(areaForPath(W, path)).toBeNull();
  });

  it("leads a player with their own sections, then the world's", () => {
    const areas = worldAreas({
      worldId: W,
      isGm: false,
      managesContent: false,
      abilitiesLabel: "Spells",
    });
    expect(areas.map((a) => [a.id, a.label])).toEqual([
      ["character", "My character"],
      ["players", "Party"],
      ["actors", "Actors"],
      ["lore", "What you know"],
      ["objectives", "What we're after"],
      ["carry", "What you carry"],
      ["overview", "The table"],
      ["scenes", "Scenes"],
      ["items", "Items"],
      ["books", "Books"],
      ["abilities", "Spells"],
    ]);
    const href = (id: string) => areas.find((a) => a.id === id)?.href;
    expect(href("character")).toBe(`/world/${W}`);
    expect(href("overview")).toBe(`/world/${W}/overview`);
    expect(href("carry")).toBe(`/world/${W}/carry`);
    expect(href("players")).toBe(`/world/${W}/players`);
  });
});
