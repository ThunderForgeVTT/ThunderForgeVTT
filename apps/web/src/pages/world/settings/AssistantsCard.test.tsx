import { describe, expect, it } from "vitest";
import {
  DEFAULT_CAPABILITIES,
  isDisabled,
  withCapability,
} from "./assistantCapabilities";

describe("the assistants card's switches", () => {
  it("starts from the defaults: Game Masters on, players off", () => {
    expect(DEFAULT_CAPABILITIES).toEqual({
      playersConnect: false,
      playersWrite: false,
      gameMastersConnect: true,
      gmCharacterWrite: false,
    });
  });

  it("keeps players' writing off while players cannot connect", () => {
    expect(isDisabled("playersWrite", DEFAULT_CAPABILITIES)).toBe(true);
    expect(withCapability(DEFAULT_CAPABILITIES, "playersWrite", true)).toEqual(
      DEFAULT_CAPABILITIES,
    );
  });

  it("lets players write once they may connect, and turns it off with them", () => {
    const connect = withCapability(
      DEFAULT_CAPABILITIES,
      "playersConnect",
      true,
    );
    expect(isDisabled("playersWrite", connect)).toBe(false);
    const write = withCapability(connect, "playersWrite", true);
    expect(write.playersWrite).toBe(true);
    const off = withCapability(write, "playersConnect", false);
    expect(off.playersWrite).toBe(false);
    expect(off.playersConnect).toBe(false);
  });

  it("changes the others alone", () => {
    expect(
      withCapability(DEFAULT_CAPABILITIES, "gameMastersConnect", false),
    ).toEqual({ ...DEFAULT_CAPABILITIES, gameMastersConnect: false });
  });
});
