// Spec 126 US4: what a rules status says, in words (R12).

import type { RulesStatus, RulesStatusKind } from "@/api/rules";

export const STATUS_LABEL: Record<RulesStatusKind, string> = {
  RUNS: "Runs",
  PARTLY: "Runs partly",
  RULING: "Needs a ruling",
};

const MISSING_LABEL: Record<string, string> = {
  save_with_condition: "a save with a condition",
  area: "an area",
  difficult_terrain: "difficult terrain",
  forced_movement: "forced movement",
  summon: "a summoning",
  healing_rider: "a healing rider",
  sight_rule: "a sight rule",
  other: "something else",
};

/** "difficult terrain", for a missing kind; the word itself when unknown. */
export function missingKindText(kind: string | null): string {
  if (!kind) return "a Game Master's note";
  return MISSING_LABEL[kind] ?? kind.replace(/_/g, " ");
}

/** One line: "Runs partly — 1 part needs a ruling". */
export function statusSummary(status: RulesStatus): string {
  const label = STATUS_LABEL[status.status];
  const left = status.unexpressed.length;
  if (status.markedByGm) return `${label} (marked by the Game Master)`;
  if (left === 0) return label;
  return `${label} — ${left} ${left === 1 ? "part needs" : "parts need"} a ruling`;
}
