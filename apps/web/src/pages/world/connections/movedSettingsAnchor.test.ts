import { describe, expect, it } from "vitest";
import { movedSettingsAnchor } from "./movedSettingsAnchor";

describe("movedSettingsAnchor", () => {
  it("sends the lore repository's old anchor to the Connections page", () => {
    expect(
      movedSettingsAnchor("/world/w1/settings/system", "#lore-repository"),
    ).toBe("/world/w1/settings/connections#lore-repository");
  });

  it("sends the authoring tools' old anchor there too", () => {
    expect(
      movedSettingsAnchor("/world/w1/settings/system/", "#authoring-tools"),
    ).toBe("/world/w1/settings/connections#authoring-tools");
  });

  it("leaves the settings page itself, and its other anchors, alone", () => {
    expect(movedSettingsAnchor("/world/w1/settings/system", "")).toBeNull();
    expect(
      movedSettingsAnchor("/world/w1/settings/system", "#assistants"),
    ).toBeNull();
  });

  it("leaves other pages alone, whatever their anchor", () => {
    expect(
      movedSettingsAnchor("/world/w1/settings/connections", "#lore-repository"),
    ).toBeNull();
    expect(movedSettingsAnchor("/world/w1", "#authoring-tools")).toBeNull();
  });
});
