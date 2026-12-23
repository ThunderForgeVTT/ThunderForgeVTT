/**
 * Spec 090 (moved from the engine sandbox, spec 083): a roll the dice crate
 * resolved, as the engine's `trigger_dice_roll` command.
 *
 * The command carries the whole `WorldRoll` in the shape `apps/web`'s
 * `buildDiceThrow` sends: every die's `rolls`, `steps`, `kept` and
 * `finalValue`. The engine animates exactly those faces, so the thrown dice
 * show the roll the page already printed. Nothing here rolls, totals or
 * decides a face; it only renames.
 */

/** `thunderforge_dice::RollResolution`, as serde writes it. */
export interface Resolution {
  formula: string;
  dice: Array<{
    /** Spec 128 adds `Faces`, a die of listed faces. */
    sides: { Numeric: number } | { Faces: number[] } | "Fate" | "Coin";
    rolls: number[];
    steps?: Array<"Reroll" | "Explode" | "Penetrate" | "Implode">;
    kept: boolean;
    final_value: number;
    /** Spec 128: the die's label, text a player typed; absent when none. */
    label?: string;
  }>;
  kind: { Total: number } | { SuccessCount: number };
}

export interface ThrowOptions {
  /** Shown by the engine beside the dice. */
  rollerName: string;
  /** A fresh id when left out. */
  id?: string;
}

/** The `trigger_dice_roll` command for one resolved roll. */
export function diceCommand(
  detail: Resolution,
  { rollerName, id = crypto.randomUUID() }: ThrowOptions,
): Record<string, unknown> {
  const total = "Total" in detail.kind;
  return {
    type: "trigger_dice_roll",
    roll: {
      id,
      rollerName,
      label: null,
      formula: detail.formula,
      bindings: [],
      resultKind: total ? "TOTAL" : "SUCCESS_COUNT",
      resultValue:
        "Total" in detail.kind ? detail.kind.Total : detail.kind.SuccessCount,
      dice: detail.dice.map((die) => ({
        sidesKind: sidesKind(die.sides),
        numericSides:
          typeof die.sides === "object" && "Numeric" in die.sides
            ? die.sides.Numeric
            : null,
        faces:
          typeof die.sides === "object" && "Faces" in die.sides
            ? die.sides.Faces
            : null,
        rolls: die.rolls,
        steps: (die.steps ?? []).map((step) => step.toUpperCase()),
        kept: die.kept,
        finalValue: die.final_value,
        label: die.label ?? null,
      })),
    },
  };
}

/** `GraphQLDieOutcome.sidesKind` for a die's `sides` as serde writes them. */
function sidesKind(sides: Resolution["dice"][number]["sides"]): string {
  if (typeof sides === "string") return sides.toUpperCase();
  return "Numeric" in sides ? "NUMERIC" : "FACES";
}
