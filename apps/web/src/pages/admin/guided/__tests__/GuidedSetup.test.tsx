import { describe, expect, it } from "vitest";
import type { ResolvedSetting } from "@/api/instanceSettings";
import {
  candidateOf,
  changesToApply,
  initialValues,
  refusalsByStep,
  reviewLines,
  validateGuidedStep,
} from "../guidedLogic";
import { MAIL_SETUP, guidedSetupHref } from "../guidedSetups";

function setting(
  key: string,
  overrides: Partial<ResolvedSetting> = {},
): ResolvedSetting {
  return {
    key,
    kind: "TEXT",
    enumOptions: [],
    value: null,
    secretState: null,
    source: "DEFAULT",
    fixedBy: null,
    editable: true,
    requirement: "OPTIONAL",
    capability: null,
    whatToSet: "",
    group: "Mail",
    section: "mail",
    defaultValue: null,
    undecryptable: false,
    ...overrides,
  };
}

const SETTINGS: ResolvedSetting[] = [
  setting("mail.enabled", {
    kind: "BOOL",
    value: "false",
    defaultValue: "false",
  }),
  setting("mail.host", { value: "old.example.org", source: "INSTANCE" }),
  setting("mail.port", { kind: "PORT", value: null, defaultValue: "587" }),
  setting("mail.security", {
    kind: "ENUM",
    enumOptions: ["none", "starttls", "implicit"],
    defaultValue: "starttls",
  }),
  setting("mail.username"),
  setting("mail.password", { secretState: "SET" }),
  setting("mail.from_address", { kind: "EMAIL" }),
  setting("mail.from_name", {
    value: "Fixed Name",
    source: "ENVIRONMENT",
    fixedBy: "THUNDERFORGE_SMTP_FROM_NAME",
    editable: false,
  }),
];

describe("a guided setup's rules (spec 115 T041)", () => {
  it("starts from what is stored, else the default; a secret starts blank", () => {
    const values = initialValues(MAIL_SETUP, SETTINGS);
    expect(values["mail.host"]).toBe("old.example.org");
    expect(values["mail.port"]).toBe("587");
    expect(values["mail.security"]).toBe("starttls");
    expect(values["mail.password"]).toBe("");
  });

  it("reviews old to new, a secret only as replaced, never a fixed key", () => {
    const values = {
      ...initialValues(MAIL_SETUP, SETTINGS),
      "mail.host": "smtp.example.org",
      "mail.password": "hunter2",
      "mail.from_address": "gm@example.org",
      "mail.from_name": "Ignored",
    };
    const lines = reviewLines(MAIL_SETUP, SETTINGS, values);
    const byKey = Object.fromEntries(lines.map((l) => [l.key, l]));
    expect(byKey["mail.host"]).toMatchObject({
      before: "old.example.org",
      after: "smtp.example.org",
    });
    expect(byKey["mail.password"]).toMatchObject({
      before: "Set",
      after: "Will be replaced",
    });
    expect(JSON.stringify(lines)).not.toContain("hunter2");
    expect(byKey["mail.from_name"]).toBeUndefined();
    // Its alsoSets: mail is switched on with the rest.
    expect(byKey["mail.enabled"]).toMatchObject({
      before: "false",
      after: "true",
    });
    // A port left at its default is still a change from "not set".
    expect(byKey["mail.port"]).toMatchObject({
      before: "Not set",
      after: "587",
    });
  });

  it("applies exactly what was reviewed, with the secret's real value", () => {
    const values = {
      ...initialValues(MAIL_SETUP, SETTINGS),
      "mail.password": "hunter2",
    };
    const changes = changesToApply(MAIL_SETUP, SETTINGS, values);
    expect(changes).toContainEqual({ key: "mail.password", value: "hunter2" });
    expect(changes).toContainEqual({ key: "mail.enabled", value: "true" });
    expect(changes.map((c) => c.key)).not.toContain("mail.host");
  });

  it("tests with a blank secret meaning the stored one", () => {
    const candidate = candidateOf(
      MAIL_SETUP,
      initialValues(MAIL_SETUP, SETTINGS),
    );
    expect(candidate).toContainEqual({ key: "mail.password", value: null });
    // Mail is off while its setup runs; the test tries it as Apply would.
    expect(candidate).toContainEqual({ key: "mail.enabled", value: "true" });
    expect(candidate).toContainEqual({
      key: "mail.host",
      value: "old.example.org",
    });
  });

  it("validates a step by the wizard's rules", () => {
    const sender = MAIL_SETUP.steps[2];
    const errors = validateGuidedStep(sender, SETTINGS, {
      "mail.from_address": "not an address",
    });
    expect(errors["mail.from_address"]).toBeDefined();
    expect(errors["mail.from_name"]).toBeUndefined();
  });

  it("sends each refusal back to the step that holds it", () => {
    const { byStep, unplaced } = refusalsByStep(MAIL_SETUP, [
      { key: "mail.password", reason: "Wrong." },
      { key: "mail.from_address", reason: "Not an address." },
      { key: "feature.something", reason: "Switched off meanwhile." },
    ]);
    expect(byStep.get(1)).toEqual({ "mail.password": "Wrong." });
    expect(byStep.get(2)).toEqual({ "mail.from_address": "Not an address." });
    expect(unplaced).toEqual([
      { key: "feature.something", reason: "Switched off meanwhile." },
    ]);
  });

  it("opens in its own section", () => {
    expect(guidedSetupHref("mail")).toBe("/admin/mail?guided=mail");
    expect(guidedSetupHref("nope")).toBeNull();
  });
});
