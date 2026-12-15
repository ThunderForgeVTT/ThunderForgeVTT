import { describe, expect, it } from "vitest";
import { groupByLetter, indexLetter } from "../LoreIndexes";

describe("spec 108 A–Z index", () => {
  it("files an entry under its first letter, past a leading article", () => {
    expect(indexLetter("The Cracked Cauldron")).toBe("C");
    expect(indexLetter("an Ember")).toBe("E");
    expect(indexLetter("Ælfric")).toBe("Æ");
    expect(indexLetter("1st Legion")).toBe("#");
  });

  it("orders letters, puts # last and sorts within a letter", () => {
    const groups = groupByLetter([
      { title: "Hesk" },
      { title: "7 Bells" },
      { title: "The Anvil" },
      { title: "hearth" },
    ]);
    expect(groups.map(([l]) => l)).toEqual(["A", "H", "#"]);
    expect(groups[1][1].map((e) => e.title)).toEqual(["hearth", "Hesk"]);
  });
});
