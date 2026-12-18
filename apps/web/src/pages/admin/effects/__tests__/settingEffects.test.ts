import { describe, expect, it } from "vitest";
import { optionLabel, settingEffect } from "../settingEffects";

describe("settingEffect (spec 115 FR-021)", () => {
  it("says what a daily picture limit means, including zero", () => {
    expect(settingEffect("imagegen.daily_per_user", "5")).toBe(
      "Each person can make 5 pictures a day.",
    );
    expect(settingEffect("imagegen.daily_per_user", "1")).toBe(
      "Each person can make 1 picture a day.",
    );
    expect(settingEffect("imagegen.daily_per_user", "0")).toMatch(
      /Nobody can make pictures/,
    );
  });

  it("warns when the mail port and security do not usually go together", () => {
    expect(
      settingEffect("mail.port", "465", { "mail.security": "starttls" }),
    ).toMatch(/expects implicit TLS/);
    expect(
      settingEffect("mail.port", "587", { "mail.security": "starttls" }),
    ).toBe("Mail is sent to port 587.");
  });

  it("says nothing for a value it cannot read, or a key it does not know", () => {
    expect(settingEffect("imagegen.daily_per_user", "lots")).toBeNull();
    expect(settingEffect("imagegen.daily_per_user", "")).toBeNull();
    expect(settingEffect("realm.name", "Anything")).toBeNull();
  });
});

describe("optionLabel (spec 115 FR-026)", () => {
  it("describes an option by what it does and marks the default", () => {
    expect(optionLabel("mail.security", "starttls", "starttls")).toBe(
      "STARTTLS: starts plain, upgrades to TLS before the password (default)",
    );
    expect(optionLabel("mail.security", "none", "starttls")).toMatch(
      /^None: unencrypted/,
    );
  });

  it("falls back to the raw option it has no words for", () => {
    expect(optionLabel("some.setting", "x", null)).toBe("x");
    expect(optionLabel("some.setting", "x", "x")).toBe("x (default)");
  });
});
