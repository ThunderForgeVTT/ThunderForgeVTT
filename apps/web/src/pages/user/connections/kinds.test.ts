import { describe, expect, it } from "vitest";
import {
  FEATURE_AI_ASSISTANTS,
  FEATURE_DISCORD_COMPANION,
  FEATURE_DNDBEYOND_IMPORT,
  FEATURE_IMAGE_GENERATION,
} from "@/api/featureFlags";
import { CONNECTION_KINDS, connectionsHref, kindForAnchor } from "./kinds";

describe("CONNECTION_KINDS (spec 114)", () => {
  it("lists assistants, local AI suites, D&D Beyond, then Discord, each under its flag", () => {
    expect(CONNECTION_KINDS.map((k) => [k.anchor, k.flag])).toEqual([
      ["assistants", FEATURE_AI_ASSISTANTS],
      ["local-ai", FEATURE_IMAGE_GENERATION],
      ["dndbeyond", FEATURE_DNDBEYOND_IMPORT],
      ["discord", FEATURE_DISCORD_COMPANION],
    ]);
  });

  it("has unique anchors and legacy paths", () => {
    const anchors = CONNECTION_KINDS.map((k) => k.anchor);
    const legacy = CONNECTION_KINDS.flatMap((k) =>
      k.legacyPath ? [k.legacyPath] : [],
    );
    expect(new Set(anchors).size).toBe(anchors.length);
    expect(new Set(legacy).size).toBe(legacy.length);
  });

  it("never describes an AI running a game (FR-015)", () => {
    for (const kind of CONNECTION_KINDS) {
      const words = `${kind.title} ${kind.description}`.toLowerCase();
      expect(words).not.toMatch(
        /game master|run(s|ning)? (a |the |your )?game|\bgm\b/,
      );
    }
  });
});

describe("kindForAnchor", () => {
  it("resolves both anchors, with or without the #", () => {
    expect(kindForAnchor("#assistants")?.anchor).toBe("assistants");
    expect(kindForAnchor("local-ai")?.anchor).toBe("local-ai");
  });

  it("gives null for anything else", () => {
    expect(kindForAnchor("#nope")).toBeNull();
    expect(kindForAnchor("")).toBeNull();
    expect(kindForAnchor("#")).toBeNull();
  });
});

describe("connectionsHref", () => {
  it("points at the section on the Connections page", () => {
    expect(connectionsHref({ anchor: "local-ai" })).toBe(
      "/settings/connections#local-ai",
    );
  });
});

describe("shareable kinds (spec 125 FR-040)", () => {
  it("only the local AI suite declares itself shareable", () => {
    const shareable = CONNECTION_KINDS.filter((kind) => kind.shareable);
    expect(shareable.map((kind) => kind.anchor)).toEqual(["local-ai"]);
    expect(shareable[0].shareable).toEqual({ kind: "LOCAL_AI" });
  });
});
