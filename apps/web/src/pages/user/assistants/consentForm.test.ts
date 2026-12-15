import { describe, expect, it } from "vitest";
import type { AssistantWorldChoice } from "@/types/assistants";
import {
  WRITING_NOT_ALLOWED,
  checkConsent,
  perspectiveOptions,
  pickFromValue,
  scopeLines,
  valueOfPick,
  writingNote,
} from "./consentForm";

const runs: AssistantWorldChoice = {
  worldId: "w1",
  name: "The Sunken Crown",
  gameMasterOffered: true,
  characters: [{ id: "a1", label: "Brother Ash" }],
  writingAllowed: true,
};

const plays: AssistantWorldChoice = {
  worldId: "w2",
  name: "Ironhold",
  gameMasterOffered: false,
  characters: [{ id: "a2", label: "Mira" }],
  writingAllowed: false,
};

describe("the consent form", () => {
  it("offers each world's perspectives as the server offered them", () => {
    expect(perspectiveOptions(runs).map((o) => o.label)).toEqual([
      "Not this world",
      "As Game Master",
      "As Brother Ash",
    ]);
    expect(perspectiveOptions(plays).map((o) => o.label)).toEqual([
      "Not this world",
      "As Mira",
    ]);
  });

  it("round-trips a pick through its option value", () => {
    for (const value of ["none", "gm", "a2"]) {
      expect(valueOfPick(pickFromValue(value))).toBe(value);
    }
  });

  it("needs at least one world and one permission", () => {
    expect(checkConsent([runs, plays], {}, ["world:read"]).error).toBe(
      "Choose at least one world.",
    );
    expect(checkConsent([runs], { w1: "gm" }, []).error).toBe(
      "Keep at least one permission.",
    );
  });

  it("sends the chosen worlds as grants", () => {
    const { grants, error } = checkConsent(
      [runs, plays],
      { w1: "gm", w2: { actorId: "a2" } },
      ["world:read"],
    );
    expect(error).toBeNull();
    expect(grants).toEqual([
      { worldId: "w1", perspective: "GAME_MASTER" },
      { worldId: "w2", perspective: "CHARACTER", actorId: "a2" },
    ]);
  });

  it("refuses what was not offered", () => {
    expect(checkConsent([plays], { w2: "gm" }, ["world:read"]).error).toMatch(
      /cannot connect as Game Master/,
    );
    expect(
      checkConsent([plays], { w2: { actorId: "a1" } }, ["world:read"]).error,
    ).toMatch(/not offered/);
  });

  it("notes worlds where writing is not allowed, only when writing is asked", () => {
    expect(
      writingNote(plays, { actorId: "a2" }, ["world:read", "lore:write"]),
    ).toBe(WRITING_NOT_ALLOWED);
    expect(writingNote(plays, { actorId: "a2" }, ["world:read"])).toBeNull();
    expect(writingNote(plays, "none", ["lore:write"])).toBeNull();
    expect(writingNote(runs, "gm", ["lore:write"])).toBeNull();
  });

  it("shows the scopes in words", () => {
    expect(
      scopeLines([
        { id: "world:read", explanation: "Read the worlds you choose" },
        { id: "x:y", explanation: "" },
      ]),
    ).toEqual(["Read the worlds you choose", "x:y"]);
  });
});
