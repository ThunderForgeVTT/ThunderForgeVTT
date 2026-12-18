import { describe, expect, it } from "vitest";
import type { ResolvedSetting } from "@/api/instanceSettings";
import { hiddenSections, type AdminFeature } from "@/api/adminFeatures";
import { settingsBySection } from "../SectionSettings";

/**
 * Spec 115 US3/US2: a setting appears in its own section, grouped by its
 * registry group; a switched-off feature's sections leave the stream.
 */

function setting(key: string, group: string, section: string): ResolvedSetting {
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
    group,
    section,
    undecryptable: false,
  };
}

const SETTINGS = [
  setting("operator.name", "Operator", "identity"),
  setting("realm.name", "Realm", "identity"),
  setting("operator.email", "Operator", "identity"),
  setting("imagegen.daily_per_user", "Image generation", "image-generation"),
  setting("feature.image_generation", "Features", "features"),
];

function feature(id: string, on: boolean, sections: string[]): AdminFeature {
  return {
    id,
    switchKey: `feature.${id}`,
    name: id,
    description: "",
    on,
    source: "DEFAULT",
    fixedBy: null,
    lockedOffBy: null,
    needs: [],
    needsUnmet: [],
    whenOn: "",
    whenOff: "",
    sections,
    guidedSetup: null,
    setupCompleted: false,
  };
}

describe("settingsBySection", () => {
  it("keeps only the section's settings, grouped in declaration order", () => {
    const groups = settingsBySection(SETTINGS, "identity");
    expect(
      groups.map(([group, items]) => [group, items.map((s) => s.key)]),
    ).toEqual([
      ["Operator", ["operator.name", "operator.email"]],
      ["Realm", ["realm.name"]],
    ]);
  });

  it("leaves out keys drawn elsewhere in the section", () => {
    expect(
      settingsBySection(SETTINGS, "image-generation", [
        "imagegen.daily_per_user",
      ]),
    ).toEqual([]);
  });

  it("puts every setting in exactly one section", () => {
    const sections = [...new Set(SETTINGS.map((s) => s.section))];
    const placed = sections.flatMap((id) =>
      settingsBySection(SETTINGS, id).flatMap(([, items]) => items),
    );
    expect(placed).toHaveLength(SETTINGS.length);
  });
});

describe("hiddenSections", () => {
  it("hides the sections of a feature that is off, naming the feature", () => {
    const hidden = hiddenSections([
      feature("image-generation", false, ["image-generation"]),
      feature("mail", true, ["mail"]),
    ]);
    expect([...hidden]).toEqual([["image-generation", "image-generation"]]);
  });

  it("hides nothing before the features are known", () => {
    expect(hiddenSections(null).size).toBe(0);
  });
});
