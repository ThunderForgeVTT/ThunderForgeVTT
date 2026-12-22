/**
 * Spec 126 (R8): an ability's or item's `RulesBlock` as the editor's form,
 * and back. What the form does not show (`parts`, the coverage reader's) is
 * kept as it was stored.
 */

export type DamageChoice = "full" | "half" | "none";

export interface RulesForm {
  hasSave: boolean;
  ability: string;
  dcFromCaster: boolean;
  dcFixed: string;
  failDamage: DamageChoice;
  failConditions: string[];
  successDamage: DamageChoice;
  successConditions: string[];
  repeat: "" | "end_of_turn" | "start_of_turn";
  concentration: boolean;
  durationKind:
    | ""
    | "rounds"
    | "minutes"
    | "end_of_next_turn"
    | "start_of_next_turn";
  durationAmount: string;
  criticalFrom: string;
  criticalSource: string;
}

type Block = Record<string, unknown>;

function record(value: unknown): Block | null {
  return value && typeof value === "object" && !Array.isArray(value)
    ? (value as Block)
    : null;
}

function damage(value: unknown): DamageChoice {
  return value === "full" || value === "half" ? value : "none";
}

function strings(value: unknown): string[] {
  return Array.isArray(value)
    ? value.filter((v): v is string => typeof v === "string")
    : [];
}

export function formOfRules(rules: Block | null): RulesForm {
  const save = record(rules?.save);
  const dc = record(save?.dc);
  const fail = record(save?.onFail);
  const success = record(save?.onSuccess);
  const repeat = record(rules?.repeat);
  const duration = record(rules?.duration);
  const critical = record(rules?.critical);
  let durationKind: RulesForm["durationKind"] = "";
  let durationAmount = "1";
  if (typeof duration?.rounds === "number") {
    durationKind = "rounds";
    durationAmount = String(duration.rounds);
  } else if (typeof duration?.minutes === "number") {
    durationKind = "minutes";
    durationAmount = String(duration.minutes);
  } else if (
    duration?.until === "end_of_next_turn" ||
    duration?.until === "start_of_next_turn"
  ) {
    durationKind = duration.until;
  }
  return {
    hasSave: save !== null,
    ability: typeof save?.ability === "string" ? save.ability : "",
    dcFromCaster: dc?.from === "caster" || dc === null,
    dcFixed: typeof dc?.fixed === "number" ? String(dc.fixed) : "",
    failDamage: damage(fail?.damage),
    failConditions: strings(fail?.conditions),
    successDamage: damage(success?.damage),
    successConditions: strings(success?.conditions),
    repeat:
      repeat?.at === "end_of_turn" || repeat?.at === "start_of_turn"
        ? repeat.at
        : "",
    concentration: rules?.concentration === true,
    durationKind,
    durationAmount,
    criticalFrom:
      typeof critical?.from === "number" ? String(critical.from) : "",
    criticalSource: typeof critical?.source === "string" ? critical.source : "",
  };
}

function outcome(
  damageChoice: DamageChoice,
  conditions: string[],
  before: unknown,
): Block {
  const kept = record(before);
  const out: Block = { damage: damageChoice, conditions };
  if (typeof kept?.ruling === "string") out.ruling = kept.ruling;
  return out;
}

/** The block to store; null when the form says nothing at all. */
export function rulesOfForm(
  form: RulesForm,
  stored: Block | null,
): Block | null {
  const out: Block = {};
  if (stored && Array.isArray(stored.parts)) out.parts = stored.parts;
  const before = record(stored?.save);
  if (form.hasSave) {
    out.save = {
      ability: form.ability.trim(),
      dc: form.dcFromCaster
        ? { from: "caster" }
        : { fixed: Number.parseInt(form.dcFixed, 10) || 0 },
      onFail: outcome(form.failDamage, form.failConditions, before?.onFail),
      onSuccess: outcome(
        form.successDamage,
        form.successConditions,
        before?.onSuccess,
      ),
    };
    if (form.repeat) out.repeat = { at: form.repeat, ends: "condition" };
  }
  if (form.concentration) out.concentration = true;
  const amount = Math.max(1, Number.parseInt(form.durationAmount, 10) || 1);
  if (form.durationKind === "rounds") out.duration = { rounds: amount };
  else if (form.durationKind === "minutes") out.duration = { minutes: amount };
  else if (form.durationKind) out.duration = { until: form.durationKind };
  const from = Number.parseInt(form.criticalFrom, 10);
  if (Number.isFinite(from)) {
    out.critical = form.criticalSource.trim()
      ? { from, source: form.criticalSource.trim() }
      : { from };
  }
  return Object.keys(out).length === 0 ? null : out;
}
