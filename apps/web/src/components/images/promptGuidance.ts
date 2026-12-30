/**
 * Spec 116: what the Generate dialog offers for "leave out" text, given
 * what the connected generators' models do with it.
 */
import type {
  NegativePromptSupport,
  ReferenceSupport,
} from "@/api/imageGeneration";

/** field: as before. field-may-be-ignored: a generator did not say.
 * tips: the model cannot leave things out; steer it instead. */
export type LeaveOutMode = "field" | "field-may-be-ignored" | "tips";

export function leaveOutMode(
  support: NegativePromptSupport | null | undefined,
): LeaveOutMode {
  if (support === "IGNORED") return "tips";
  if (support === "UNKNOWN") return "field-may-be-ignored";
  return "field";
}

const NEGATION = /(?<![\p{L}\p{N}'])(no|not|without)(?![\p{L}\p{N}])/iu;

/** The first whole-word "no", "not" or "without" in a description,
 * lower-cased, or null. A hint only: never blocks or rewrites. */
export function negationIn(description: string): string | null {
  const found = NEGATION.exec(description);
  return found ? found[1].toLowerCase() : null;
}

/** What a connected generator said, for its line under Connections. */
export function leaveOutLabel(
  support: NegativePromptSupport | null | undefined,
): string | null {
  if (support === "HONOURED") return "Leave out: used";
  if (support === "IGNORED") return "Leave out: not used";
  if (support === "UNKNOWN") return "Leave out: not reported";
  return null;
}

/** Spec 129: whether it can paint from reference pictures, for the same
 * line. A generator that has not said is treated as one that cannot. */
export function referencesLabel(
  support: ReferenceSupport | null | undefined,
): string | null {
  if (support === "SUPPORTED") return "Can paint from reference pictures";
  if (support === "UNSUPPORTED") return "Cannot paint from reference pictures";
  if (support === "UNKNOWN")
    return "Has not said whether it can paint from reference pictures";
  return null;
}
