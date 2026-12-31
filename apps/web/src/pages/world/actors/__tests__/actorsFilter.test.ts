import { describe, expect, it } from "vitest";
import type { GalleryActor } from "@/api/actorsGallery";
import {
  clearNarrowing,
  isNarrowed,
  readChoice,
  toggleFilter,
  writeChoice,
} from "../actorsChoice";
import { filterActors } from "../actorsFilter";

let next = 0;
function actor(label: string, over: Partial<GalleryActor> = {}): GalleryActor {
  next += 1;
  return {
    actorId: `actor-${String(next).padStart(4, "0")}`,
    label,
    description: null,
    isNpc: false,
    isUnique: false,
    visibleToPlayers: true,
    offered: false,
    player: null,
    mayEdit: true,
    mayChangeImagery: true,
    changedAt: "2026-12-01T00:00:00Z",
    level: null,
    classes: [],
    race: null,
    creatureType: null,
    homeTown: null,
    faction: null,
    ...over,
  };
}
const npc = (label: string, over: Partial<GalleryActor> = {}) =>
  actor(label, { isNpc: true, visibleToPlayers: false, ...over });
const mira = { memberId: "m1", userId: "u1", username: "Mira" };

const FIELDS = [
  { key: "LEVEL" as const, label: "Level" },
  { key: "CLASS" as const, label: "Class" },
  { key: "TYPE" as const, label: "Creature type" },
];
const WORLD = [
  npc("Goblin boss", { creatureType: "humanoid" }),
  npc("Wolf", { creatureType: "Beast", visibleToPlayers: true }),
  npc("Old Tam"),
  actor("Tova", { player: mira, level: 5, classes: ["Wizard"] }),
  actor("Bram", { level: 6, classes: ["Fighter", "Rogue"] }),
  actor("Élan", { level: 2, classes: ["fighter"] }),
];
const choose = (query: string) => readChoice(new URLSearchParams(query));
const run = (query: string, actors = WORLD) =>
  filterActors(actors, FIELDS, choose(query));
const names = (query: string) => run(query).matches.map((a) => a.label);

describe("the choice in the address", () => {
  it("leaves defaults out and keeps what isn't ours", () => {
    const params = new URLSearchParams("from=party&show=npcs&class=A&class=B");
    const choice = readChoice(params);
    expect(choice.filters.class).toEqual(["A", "B"]);
    expect(writeChoice(params, choice).toString()).toBe(params.toString());
    expect(writeChoice(params, clearNarrowing(choice)).toString()).toBe(
      "from=party",
    );
  });

  it("reads nonsense as the default", () => {
    const choice = choose("show=xyz&sort=xyz&group=xyz");
    expect(choice).toMatchObject({
      show: "everyone",
      sort: "default",
      group: "type",
    });
    expect(isNarrowed(choice)).toBe(false);
  });

  it("toggles a value whatever its case", () => {
    const on = toggleFilter(choose(""), "class", "Fighter");
    expect(on.filters.class).toEqual(["Fighter"]);
    expect(toggleFilter(on, "class", "fighter").filters.class).toEqual([]);
  });
});

describe("which actors match", () => {
  it("puts unassigned characters first, only in the default order", () => {
    expect(names("show=characters")).toEqual(["Bram", "Élan", "Tova"]);
    expect(names("show=characters&sort=level")).toEqual([
      "Bram",
      "Tova",
      "Élan",
    ]);
  });

  it("shows only unassigned characters", () => {
    expect(names("show=unassigned")).toEqual(["Bram", "Élan"]);
  });

  it("finds a name by any of its words, without accents or case", () => {
    expect(names("q=ELAN")).toEqual(["Élan"]);
    expect(names("q=boss+gob")).toEqual(["Goblin boss"]);
  });

  it("takes any value of one filter and all of the filters", () => {
    expect(names("class=wizard&class=Rogue")).toEqual(["Bram", "Tova"]);
    expect(names("class=fighter&level=2")).toEqual(["Élan"]);
    expect(names("visible=yes")).toEqual(["Wolf"]);
    expect(names("player=m1")).toEqual(["Tova"]);
    expect(names("player=nobody")).toEqual([]);
  });

  it("sorts by the newest change", () => {
    const old = actor("Old", { changedAt: "2026-01-01T00:00:00Z" });
    const fresh = actor("Fresh", { changedAt: "2026-12-30T00:00:00Z" });
    expect(run("sort=changed", [old, fresh]).matches).toEqual([fresh, old]);
  });
});

describe("filters", () => {
  const facet = (query: string, key: string) =>
    run(query).facets.find((f) => f.key === key);

  it("offers only what the world has, in the system's words", () => {
    expect(run("").facets.map((f) => f.label)).toEqual([
      "Player",
      "Level",
      "Class",
      "Creature type",
      "Visible to players",
    ]);
  });

  it("counts what each value would leave, the other filters kept", () => {
    const counts = (query: string) =>
      facet(query, "class")?.values.map((v) => [v.label, v.count]);
    expect(counts("")).toEqual([
      ["Fighter", 2],
      ["Rogue", 1],
      ["Wizard", 1],
    ]);
    // Choosing one class must not make the others look empty.
    expect(counts("class=Wizard")).toEqual(counts(""));
    expect(counts("level=2")).toEqual([
      ["Fighter", 1],
      ["Rogue", 0],
      ["Wizard", 0],
    ]);
  });

  it("keeps a chosen value nobody has, so it can be taken away", () => {
    expect(facet("race=Elf", "race")?.values).toEqual([
      { value: "Elf", label: "Elf", count: 0, selected: true },
    ]);
    // An id from the address says nothing about who it was.
    expect(facet("player=secret", "player")?.values.at(-1)?.label).toBe(
      "Someone else",
    );
  });

  it("counts the quick choices over the whole world", () => {
    expect(run("q=wolf").counts).toEqual({
      everyone: 6,
      unassigned: 2,
      characters: 3,
      npcs: 3,
    });
  });
});

describe("groups of NPCs", () => {
  const labels = (query: string, actors = WORLD) =>
    run(query, actors).npcs.map((g) => g.label);

  it("groups by type, those without one last", () => {
    expect(labels("")).toEqual(["Beast", "humanoid", "No creature type"]);
  });

  it("does not group when asked not to, or when nobody has a type", () => {
    expect(labels("group=none")).toEqual([undefined]);
    expect(labels("", [npc("Tam")])).toEqual([undefined]);
  });
});

describe("home towns and factions", () => {
  const at = (text: string) => ({ text, loreEntryId: null, loreSlug: null });
  const people = [
    npc("Aldo", { homeTown: at("Oakford"), faction: at("The Watch") }),
    npc("Berta", { homeTown: at("oakford") }),
    npc("Cord"),
    actor("Dara", { homeTown: at("Ashmere"), faction: at("The Watch") }),
  ];
  const found = (query: string) =>
    run(query, people).matches.map((a) => a.label);
  const values = (key: string, query = "") =>
    run(query, people)
      .facets.find((f) => f.key === key)
      ?.values.map((v) => [v.label, v.count]);

  it("filters by either, and by having none", () => {
    expect(found("home=OAKFORD&sort=name")).toEqual(["Aldo", "Berta"]);
    expect(found("home=none")).toEqual(["Cord"]);
    expect(found("faction=The+Watch&home=Ashmere")).toEqual(["Dara"]);
    expect(values("home")).toEqual([
      ["Ashmere", 1],
      ["Oakford", 2],
      ["No home town", 1],
    ]);
    expect(values("faction")?.at(-1)).toEqual(["No faction", 2]);
  });

  it("offers neither filter while nobody has one", () => {
    expect(run("").facets.some((f) => f.key === "home")).toBe(false);
    // Unless it is chosen, so it can be taken away.
    expect(run("home=none").facets.some((f) => f.key === "home")).toBe(true);
  });

  it("finds an actor by its home town or faction", () => {
    expect(found("q=oakf&sort=name")).toEqual(["Aldo", "Berta"]);
    expect(found("q=watch+dara")).toEqual(["Dara"]);
  });

  it("sorts by home town, those without one last", () => {
    expect(found("sort=home")).toEqual(["Dara", "Aldo", "Berta", "Cord"]);
  });

  it("groups NPCs by either", () => {
    const labels = (query: string) =>
      run(query, people).npcs.map((g) => [g.label, g.items.length]);
    expect(labels("group=home")).toEqual([
      ["Oakford", 2],
      ["No home town", 1],
    ]);
    expect(labels("group=faction")).toEqual([
      ["The Watch", 1],
      ["No faction", 2],
    ]);
  });
});

it("narrows 200 actors well within a keystroke", () => {
  const many = Array.from({ length: 200 }, (_, i) =>
    actor(`Actor ${i}`, { level: i % 20, classes: [`Class ${i % 12}`] }),
  );
  const start = performance.now();
  const result = run("q=actor&class=Class+3&sort=level", many);
  expect(result.matches.length).toBeGreaterThan(0);
  expect(performance.now() - start).toBeLessThan(200);
});
