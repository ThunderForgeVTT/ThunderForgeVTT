import type { WorldAssistantCapabilitiesInput } from "@/types/assistants";

/** Spec 107 FR-027: a world's assistant capabilities, as the card edits them. */

export type CapabilityKey = keyof WorldAssistantCapabilitiesInput;

export const DEFAULT_CAPABILITIES: WorldAssistantCapabilitiesInput = {
  playersConnect: false,
  playersWrite: false,
  gameMastersConnect: true,
  gmCharacterWrite: false,
};

export interface CapabilityLine {
  key: CapabilityKey;
  label: string;
  /** What turning it on, or off, does: stated, not implied. */
  consequence: string;
}

export const CAPABILITY_LINES: CapabilityLine[] = [
  {
    key: "gameMastersConnect",
    label: "Game Masters may connect assistants",
    consequence:
      "A Game Master's assistant reads what that Game Master sees. Turning this off ends those assistants' access to this world.",
  },
  {
    key: "gmCharacterWrite",
    label: "A Game Master's assistant may write as their character",
    consequence:
      "Only for the character they connected as. Off, it still reads as that character.",
  },
  {
    key: "playersConnect",
    label: "Players may connect assistants",
    consequence:
      "Players' assistants can read what their player sees, and nothing more. Turning this off ends those assistants' access to this world.",
  },
  {
    key: "playersWrite",
    label: "Players' assistants may write",
    consequence:
      "They write only what their player may already write. Off, they still read.",
  },
];

/** Players' writing waits on players connecting. */
export function isDisabled(
  key: CapabilityKey,
  current: WorldAssistantCapabilitiesInput,
): boolean {
  return key === "playersWrite" && !current.playersConnect;
}

/** The capabilities after one switch changes. */
export function withCapability(
  current: WorldAssistantCapabilitiesInput,
  key: CapabilityKey,
  on: boolean,
): WorldAssistantCapabilitiesInput {
  if (isDisabled(key, current)) return current;
  const next = { ...current, [key]: on };
  if (key === "playersConnect" && !on) next.playersWrite = false;
  return next;
}
