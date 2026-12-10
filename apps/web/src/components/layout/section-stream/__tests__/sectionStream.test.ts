import { describe, expect, it } from "vitest";
import { activeSectionIndex, sectionForLocation } from "../sectionStream";

const world = [
  { id: "overview", href: "/world/w1" },
  { id: "scenes", href: "/world/w1/scenes" },
  { id: "npcs", href: "/world/w1/compendium?tab=npcs" },
  { id: "lore", href: "/world/w1/compendium?tab=lore" },
  { id: "settings", href: "/world/w1/settings/system" },
];

const idFor = (pathname: string, search = "") =>
  sectionForLocation(world, pathname, search)?.id ?? null;

describe("sectionForLocation", () => {
  it("names the section a plain path belongs to", () => {
    expect(idFor("/world/w1")).toBe("overview");
    expect(idFor("/world/w1/scenes")).toBe("scenes");
    expect(idFor("/world/w1/settings/system")).toBe("settings");
  });

  it("tells sections that share a path apart by their query", () => {
    expect(idFor("/world/w1/compendium", "?tab=lore")).toBe("lore");
    expect(idFor("/world/w1/compendium", "?tab=npcs")).toBe("npcs");
  });

  it("lands a path no query picks out on its first section", () => {
    expect(idFor("/world/w1/compendium")).toBe("npcs");
    expect(idFor("/world/w1/compendium", "?tab=nonsense")).toBe("npcs");
  });

  it("ignores a section's own parameters and a trailing slash", () => {
    expect(idFor("/world/w1/scenes/", "?filter=hidden")).toBe("scenes");
    expect(idFor("/world/w1/compendium", "?q=goblin&tab=lore")).toBe("lore");
  });

  it("names nothing for a path outside the stream", () => {
    expect(idFor("/world/w1/scenes/s9")).toBeNull();
    expect(idFor("/world/w2")).toBeNull();
  });
});

describe("activeSectionIndex", () => {
  it("is the first section before any has reached the line", () => {
    expect(activeSectionIndex([200, 900, 1600], 120)).toBe(0);
  });

  it("is the last section whose top has risen to the line", () => {
    expect(activeSectionIndex([-800, -100, 120, 700], 120)).toBe(2);
    expect(activeSectionIndex([-800, -100, 121, 700], 120)).toBe(1);
  });

  it("copes with no sections", () => {
    expect(activeSectionIndex([], 120)).toBe(0);
  });
});
