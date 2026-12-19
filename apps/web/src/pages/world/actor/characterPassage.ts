/**
 * Spec 120 FR-029: the timings of a character's passage, the moment one
 * character's story ends and another's begins. Short and quiet: the fade to
 * black over the old name, a held beat, the fade in of the new character.
 * With reduced motion there is no fade to black, only a brief cross-fade.
 */
export type PassageMotion = "full" | "reduced";

export interface PassageTimings {
  /** The review darkening over the old name, before leaving it. */
  outMs: number;
  /** The character page starting dark, then lifting. */
  inMs: number;
  /** How long the dark is held on the new page before it lifts. */
  holdMs: number;
}

export const PASSAGE_TIMINGS: Record<PassageMotion, PassageTimings> = {
  full: { outMs: 700, holdMs: 350, inMs: 900 },
  reduced: { outMs: 0, holdMs: 0, inMs: 150 },
};

/** The whole passage never runs past about two seconds (FR-029). */
export const PASSAGE_LIMIT_MS = 2000;

export function passageMotion(
  matchMedia: ((query: string) => { matches: boolean }) | undefined,
): PassageMotion {
  if (!matchMedia) return "reduced";
  return matchMedia("(prefers-reduced-motion: reduce)").matches
    ? "reduced"
    : "full";
}

/** Router state the review leaves for the character page. */
export interface PassageState {
  passage: { from: string; to: string };
}

export function readPassage(state: unknown): PassageState["passage"] | null {
  if (!state || typeof state !== "object") return null;
  const passage = (state as { passage?: unknown }).passage;
  if (!passage || typeof passage !== "object") return null;
  const { from, to } = passage as { from?: unknown; to?: unknown };
  return typeof from === "string" && typeof to === "string"
    ? { from, to }
    : null;
}
