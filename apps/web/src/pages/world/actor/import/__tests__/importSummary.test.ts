import { describe, expect, it } from "vitest";
import type {
  SheetContentChange,
  SheetFieldChange,
  SheetImportPlan,
} from "@/api/sheetImport";
import { summarizePlan, summaryParts, summaryText } from "../importSummary";

/** Spec 120 FR-018, FR-019: an upload's changes, counted. */

const field = (
  target: string,
  old: unknown,
  next: unknown,
  playState = false,
): SheetFieldChange => ({
  path: target,
  target,
  old,
  new: next,
  certainty: "READ",
  reason: null,
  source: null,
  playState,
});

const content = (
  name: string,
  over: Partial<SheetContentChange> = {},
): SheetContentChange => ({
  kind: "spell",
  name,
  resolution: "WORLD",
  worldId: null,
  stagedId: null,
  removed: false,
  linked: false,
  link: {
    prepared: null,
    uses: null,
    recharge: null,
    quantity: null,
    attuned: null,
    equipped: null,
    choice: null,
    grantedBy: [],
  },
  fields: {},
  ...over,
});

const plan = (
  over: Partial<SheetImportPlan>,
): Pick<
  SheetImportPlan,
  "fields" | "content" | "keptInPlay" | "isReimport"
> => ({
  fields: [],
  content: [],
  keptInPlay: [],
  isReimport: true,
  ...over,
});

const reimport = plan({
  fields: [
    field("trait_data.level", 5, 6),
    field("ability_data.strength", 13, 13),
    field("trait_data.notes", null, "new"),
    field("resource_data.current_hp", 12, 44, true),
  ],
  content: [
    content("Shield", { linked: true }),
    content("Fireball", { resolution: "STAGED_NEW" }),
    content("Misty Step", { resolution: "WORLD" }),
    content("Mage Armor", { linked: true, removed: true }),
    content("Bless", { linked: true, resolution: "STAGED_EXISTING" }),
    content("Haste", { linked: true, resolution: "DIFFERS" }),
  ],
  keptInPlay: [{ target: "resource_data.current_hp", current: 12, sheet: 44 }],
});

describe("summarizePlan", () => {
  it("counts changes, additions, removals, staging and kept play values", () => {
    expect(summarizePlan(reimport, [])).toEqual({
      changed: 2,
      added: 2,
      removed: 1,
      staged: 2,
      kept: 1,
      isReimport: true,
    });
  });

  it("counts a kept play value as a change once it is chosen to overwrite", () => {
    const summary = summarizePlan(reimport, ["resource_data.current_hp"]);
    expect(summary.changed).toBe(3);
    expect(summary.kept).toBe(0);
  });
});

describe("summaryText", () => {
  it("names each non-zero count", () => {
    expect(summaryText(summarizePlan(reimport, []))).toBe(
      "This upload changes the character: 2 values change, 2 added, 1 removed, 2 await the GM, 1 play value kept.",
    );
  });

  it("reads as what the sheet writes on a first import", () => {
    const first = summarizePlan(
      plan({ isReimport: false, fields: [field("trait_data.level", null, 1)] }),
      [],
    );
    expect(summaryText(first)).toBe(
      "The sheet writes the character: 1 value written.",
    );
  });

  it("says nothing changes when nothing does", () => {
    expect(summaryParts(summarizePlan(plan({}), []))).toEqual([]);
    expect(summaryText(summarizePlan(plan({}), []))).toBe(
      "Nothing changes: the character already matches this sheet.",
    );
  });
});
