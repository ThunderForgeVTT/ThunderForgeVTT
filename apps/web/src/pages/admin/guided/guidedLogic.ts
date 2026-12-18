import type { ResolvedSetting } from "@/api/instanceSettings";
import type { ApplyRefusal, SettingValue } from "@/api/adminFeatures";
import { validateSettingValue } from "@/services/instanceSetup";
import { asRequiredSetting } from "../components/InstanceSettingsPanel";
import type { GuidedSetupDefinition, GuidedStep } from "./guidedSetups";

/**
 * Spec 115 US4, the parts of a guided setup that are rules rather than
 * drawing: where it starts, what it will change, and where a refusal goes.
 * Pure, so they are tested without a browser (T041).
 */

export type Values = Record<string, string>;

const isSecret = (setting: ResolvedSetting) => setting.secretState !== null;

/** Every key a setup asks for, in step order. */
export function keysOf(definition: GuidedSetupDefinition): string[] {
  return definition.steps.flatMap((step) => step.keys);
}

/**
 * Where a setup starts (FR-019): the stored value, else the declared
 * default; a secret starts blank, which means "keep the stored one".
 */
export function initialValues(
  definition: GuidedSetupDefinition,
  settings: readonly ResolvedSetting[],
): Values {
  const byKey = new Map(settings.map((s) => [s.key, s]));
  const values: Values = {};
  for (const key of keysOf(definition)) {
    const setting = byKey.get(key);
    if (!setting || isSecret(setting)) {
      values[key] = "";
      continue;
    }
    values[key] = setting.value ?? setting.defaultValue ?? "";
  }
  return values;
}

/** The errors on one step, by the rules the wizard and the rows use. */
export function validateGuidedStep(
  step: GuidedStep,
  settings: readonly ResolvedSetting[],
  values: Values,
): Record<string, string> {
  const errors: Record<string, string> = {};
  for (const key of step.keys) {
    const setting = settings.find((s) => s.key === key);
    if (!setting || !setting.editable) continue;
    const problem = validateSettingValue(
      asRequiredSetting(setting),
      values[key] ?? "",
    );
    if (problem) errors[key] = problem;
  }
  return errors;
}

export interface ReviewLine {
  key: string;
  before: string;
  after: string;
  secret: boolean;
}

function shown(value: string | null | undefined): string {
  return value == null || value === "" ? "Not set" : value;
}

/**
 * What Apply will change, old to new (FR-021). A key the environment fixed
 * is never in it; a secret left blank is not a change, and a typed secret
 * reads only "will be replaced".
 */
export function reviewLines(
  definition: GuidedSetupDefinition,
  settings: readonly ResolvedSetting[],
  values: Values,
): ReviewLine[] {
  const byKey = new Map(settings.map((s) => [s.key, s]));
  const wanted: [string, string][] = [
    ...keysOf(definition).map((key): [string, string] => [
      key,
      values[key] ?? "",
    ]),
    ...Object.entries(definition.alsoSets ?? {}),
  ];
  const lines: ReviewLine[] = [];
  for (const [key, raw] of wanted) {
    const setting = byKey.get(key);
    if (!setting || !setting.editable) continue;
    const next = raw.trim();
    if (isSecret(setting)) {
      if (next === "") continue;
      lines.push({
        key,
        before: setting.secretState === "SET" ? "Set" : "Not set",
        after: "Will be replaced",
        secret: true,
      });
      continue;
    }
    const before = setting.value ?? "";
    if (next === before.trim()) continue;
    lines.push({
      key,
      before: shown(before),
      after: shown(next),
      secret: false,
    });
  }
  return lines;
}

/** The one write Apply sends: every reviewed change, and nothing else. */
export function changesToApply(
  definition: GuidedSetupDefinition,
  settings: readonly ResolvedSetting[],
  values: Values,
): SettingValue[] {
  const all: Values = { ...values, ...(definition.alsoSets ?? {}) };
  return reviewLines(definition, settings, values).map(({ key }) => {
    const value = (all[key] ?? "").trim();
    return { key, value: value === "" ? null : value };
  });
}

/** The candidate a test sends: every value typed for its settings. */
export function candidateOf(
  definition: GuidedSetupDefinition,
  values: Values,
): SettingValue[] {
  // What Apply would also set is part of what is tested: mail is still off
  // while its setup runs, and a test with it off could only say so.
  const also = Object.entries(definition.alsoSets ?? {}).map(
    ([key, value]) => ({ key, value }),
  );
  return [
    ...keysOf(definition).map((key) => ({
      key,
      value: (values[key] ?? "").trim() === "" ? null : values[key].trim(),
    })),
    ...also.filter(({ key }) => !keysOf(definition).includes(key)),
  ];
}

/**
 * Where each refusal is shown (FR-021): at the step holding its key. A
 * refusal for a key no step holds (a needed feature, `alsoSets`) is shown on
 * the review.
 */
export function refusalsByStep(
  definition: GuidedSetupDefinition,
  refusals: readonly ApplyRefusal[],
): { byStep: Map<number, Record<string, string>>; unplaced: ApplyRefusal[] } {
  const byStep = new Map<number, Record<string, string>>();
  const unplaced: ApplyRefusal[] = [];
  for (const refusal of refusals) {
    const index = definition.steps.findIndex((step) =>
      step.keys.includes(refusal.key),
    );
    if (index < 0) {
      unplaced.push(refusal);
      continue;
    }
    byStep.set(index, { ...byStep.get(index), [refusal.key]: refusal.reason });
  }
  return { byStep, unplaced };
}
