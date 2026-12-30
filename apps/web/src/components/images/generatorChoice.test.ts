import { describe, expect, it } from "vitest";
import type { GeneratorChoice } from "@/api/imageGeneration";
import {
  defaultGeneratorChoice,
  generatorChoiceKey,
  generatorStateWords,
  generatorUsable,
  notForThisPicture,
  offersGeneratorChoice,
  rememberGeneratorChoice,
  rememberedGeneratorChoice,
  sharedGeneratorLine,
  unavailableReason,
  type ChoiceStorage,
} from "./generatorChoice";

/** Spec 125 T033: the Generate dialog's choice of generator. */

const own: GeneratorChoice = {
  shareId: null,
  label: "Your generator",
  state: "ONLINE",
  remainingToday: 20,
  resetsAt: null,
  references: "SUPPORTED",
  referencesNotice: null,
};

function shared(
  shareId: string,
  sharer: string,
  state: GeneratorChoice["state"] = "ONLINE",
  resetsAt: string | null = null,
): GeneratorChoice {
  return {
    shareId,
    label: `${sharer}'s generator`,
    state,
    remainingToday: state === "AT_LIMIT" ? 0 : null,
    resetsAt,
    references: "SUPPORTED",
    referencesNotice: null,
  };
}

function memory(): ChoiceStorage & { items: Map<string, string> } {
  const items = new Map<string, string>();
  return {
    items,
    getItem: (key) => items.get(key) ?? null,
    setItem: (key, value) => void items.set(key, value),
  };
}

describe("the generator's state, in words", () => {
  it("names each state as contracts/ui.md does", () => {
    expect(generatorStateWords(own)).toBe("Online");
    expect(generatorStateWords(shared("s1", "Ada", "OFFLINE"))).toBe("Offline");
    expect(generatorStateWords(shared("s1", "Ada", "PAUSED"))).toBe("Paused");
  });

  it("says when a reached limit resets", () => {
    const at = "2026-12-21T18:40:00Z";
    const choice = shared("s1", "Ada", "AT_LIMIT", at);
    expect(generatorStateWords(choice, { formatTime: () => "18:40" })).toBe(
      "Limit reached, resets at 18:40",
    );
    // The default formats in local time, hours and minutes.
    const local = new Date(at);
    const hhmm = `${String(local.getHours()).padStart(2, "0")}:${String(
      local.getMinutes(),
    ).padStart(2, "0")}`;
    expect(generatorStateWords(choice)).toBe(
      `Limit reached, resets at ${hhmm}`,
    );
  });

  it("says a share that does not reach this picture is not for it, before anything else", () => {
    expect(
      generatorStateWords(shared("s1", "Ada"), { notForThisPicture: true }),
    ).toBe("Not for this picture");
    expect(
      generatorStateWords(shared("s1", "Ada", "OFFLINE"), {
        notForThisPicture: true,
      }),
    ).toBe("Not for this picture");
  });

  it("only an online generator that reaches the picture may be chosen", () => {
    expect(generatorUsable(own)).toBe(true);
    expect(generatorUsable(shared("s1", "Ada"))).toBe(true);
    for (const state of ["OFFLINE", "PAUSED", "AT_LIMIT"] as const) {
      expect(generatorUsable(shared("s1", "Ada", state)), state).toBe(false);
    }
    expect(
      generatorUsable(shared("s1", "Ada"), { notForThisPicture: true }),
    ).toBe(false);
  });
});

describe("whether to offer a choice", () => {
  it("offers one only with more than one generator", () => {
    expect(offersGeneratorChoice([])).toBe(false);
    expect(offersGeneratorChoice([own])).toBe(false);
    expect(offersGeneratorChoice([shared("s1", "Ada")])).toBe(false);
    expect(offersGeneratorChoice([own, shared("s1", "Ada")])).toBe(true);
    expect(
      offersGeneratorChoice([shared("s1", "Ada"), shared("s2", "Bo")]),
    ).toBe(true);
  });
});

describe("the remembered choice, per world", () => {
  it("is kept under tf.generator.<worldId>", () => {
    expect(generatorChoiceKey("w-1")).toBe("tf.generator.w-1");
  });

  it("remembers a share, and one's own, apart for each world", () => {
    const storage = memory();
    expect(rememberedGeneratorChoice(storage, "w-1")).toBeUndefined();
    rememberGeneratorChoice(storage, "w-1", "s1");
    rememberGeneratorChoice(storage, "w-2", null);
    expect(rememberedGeneratorChoice(storage, "w-1")).toBe("s1");
    expect(rememberedGeneratorChoice(storage, "w-2")).toBeNull();
    expect(storage.items.has("tf.generator.w-1")).toBe(true);
  });

  it("a storage that throws remembers nothing, and says so quietly", () => {
    const broken: ChoiceStorage = {
      getItem: () => {
        throw new Error("denied");
      },
      setItem: () => {
        throw new Error("denied");
      },
    };
    expect(rememberedGeneratorChoice(broken, "w-1")).toBeUndefined();
    expect(() => rememberGeneratorChoice(broken, "w-1", "s1")).not.toThrow();
  });
});

describe("the default choice", () => {
  const ada = shared("s1", "Ada");
  const bo = shared("s2", "Bo");

  it("is one's own generator while it is online", () => {
    expect(defaultGeneratorChoice([own, ada], undefined)).toBeNull();
    expect(defaultGeneratorChoice([own, ada], "s1")).toBeNull();
  });

  it("otherwise is the last choice made in the world, while it is still offered and usable", () => {
    const ownOff = { ...own, state: "OFFLINE" as const };
    expect(defaultGeneratorChoice([ownOff, ada, bo], "s2")).toBe("s2");
    expect(defaultGeneratorChoice([ada, bo], "s2")).toBe("s2");
  });

  it("falls back to the first usable share when the last is gone or unusable", () => {
    expect(defaultGeneratorChoice([ada, bo], "gone")).toBe("s1");
    expect(
      defaultGeneratorChoice([shared("s1", "Ada", "PAUSED"), bo], "s1"),
    ).toBe("s2");
    expect(defaultGeneratorChoice([ada, bo], undefined)).toBe("s1");
  });

  // Owner, 2026-12-22: Generate stays offered while a share is listed, so
  // with nothing usable the dialog opens on a share, to say why it waits.
  it("with nothing usable, is the last choice if still offered, else the first share", () => {
    const ownOff = { ...own, state: "OFFLINE" as const };
    const adaPaused = shared("s1", "Ada", "PAUSED");
    const boFull = shared("s2", "Bo", "AT_LIMIT");
    expect(defaultGeneratorChoice([ownOff, adaPaused, boFull], "s2")).toBe(
      "s2",
    );
    expect(defaultGeneratorChoice([ownOff, adaPaused], undefined)).toBe("s1");
    expect(defaultGeneratorChoice([ownOff, adaPaused], null)).toBe("s1");
    expect(defaultGeneratorChoice([ownOff], undefined)).toBeNull();
    expect(defaultGeneratorChoice([], undefined)).toBeNull();
  });
});

describe("why the chosen generator cannot be used now", () => {
  it("names when a reached limit resets", () => {
    expect(
      unavailableReason(
        shared("s1", "Ada", "AT_LIMIT", "2026-12-22T18:40:00Z"),
        { formatTime: () => "18:40" },
      ),
    ).toBe("Limit reached, resets at 18:40");
  });

  it("names who paused it", () => {
    expect(unavailableReason(shared("s1", "Ada", "PAUSED"))).toBe(
      "Paused by Ada",
    );
  });

  it("says whose generator is offline", () => {
    expect(unavailableReason(shared("s1", "Ada", "OFFLINE"))).toBe(
      "Ada's generator is offline",
    );
    expect(unavailableReason({ ...own, state: "OFFLINE" })).toBe(
      "Your generator is offline",
    );
  });

  it("says when the share's rules leave this picture out", () => {
    expect(
      unavailableReason(shared("s1", "Ada"), { notForThisPicture: true }),
    ).toBe("Ada's share does not cover this picture");
  });

  it("is nothing while the generator can be used", () => {
    expect(unavailableReason(shared("s1", "Ada"))).toBeNull();
    expect(unavailableReason(own)).toBeNull();
  });
});

describe("the line under the prompt (OD1, FR-050)", () => {
  it("names the sharer while a shared generator is chosen", () => {
    expect(sharedGeneratorLine(shared("s1", "Ada"), "Ada")).toBe(
      "Made on Ada's computer, which receives your description to draw it.",
    );
  });

  it("is never shown for one's own generator, or with none chosen", () => {
    expect(sharedGeneratorLine(own, "Ada")).toBeNull();
    expect(sharedGeneratorLine(own, null)).toBeNull();
    expect(sharedGeneratorLine(null, "Ada")).toBeNull();
  });
});

describe("which pictures a share reaches", () => {
  const own = { targets: "OWN_CHARACTERS" as const };
  const all = { targets: "WHAT_THEY_MAY_CHANGE" as const };

  it("own characters reach an actor's portrait and token, and nothing else", () => {
    expect(notForThisPicture(own, { kind: "ACTOR", role: "portrait" })).toBe(
      false,
    );
    expect(notForThisPicture(own, { kind: "ACTOR", role: "token" })).toBe(
      false,
    );
    expect(notForThisPicture(own, { kind: "LORE_ENTRY", role: "cover" })).toBe(
      true,
    );
    expect(notForThisPicture(own, { kind: "WORLD", role: "map" })).toBe(true);
  });

  it("anything they may change, or rules not read yet, leave nothing out here", () => {
    expect(notForThisPicture(all, { kind: "SCENE", role: "background" })).toBe(
      false,
    );
    expect(notForThisPicture(undefined, { kind: "WORLD", role: "map" })).toBe(
      false,
    );
  });
});
