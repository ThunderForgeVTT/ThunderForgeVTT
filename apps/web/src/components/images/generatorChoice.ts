import type { ConnectionShareRules } from "@/api/connectionSharing";
import type {
  GeneratorChoice,
  ImageGenerationTarget,
} from "@/api/imageGeneration";

/**
 * Spec 125 (contracts/ui.md, "Generate dialog"): the choice of generator in
 * the Generate dialog, without React, so its rules are tested alone.
 */

/** What remembers the last choice per world; `localStorage` in the app. */
export type ChoiceStorage = Pick<Storage, "getItem" | "setItem">;

/** What the remembered value is for one's own generator. */
const OWN = "own";

/** The `localStorage` key a world's last choice is kept under. */
export function generatorChoiceKey(worldId: string): string {
  return `tf.generator.${worldId}`;
}

/** The last choice made in a world: a share id, null for one's own, or
 * undefined when nothing is remembered. */
export function rememberedGeneratorChoice(
  storage: ChoiceStorage,
  worldId: string,
): string | null | undefined {
  let value: string | null;
  try {
    value = storage.getItem(generatorChoiceKey(worldId));
  } catch {
    return undefined;
  }
  if (value === null || value === "") return undefined;
  return value === OWN ? null : value;
}

export function rememberGeneratorChoice(
  storage: ChoiceStorage,
  worldId: string,
  shareId: string | null,
): void {
  try {
    storage.setItem(generatorChoiceKey(worldId), shareId ?? OWN);
  } catch {
    // Private browsing or a full store: the choice is simply not kept.
  }
}

export interface ChoiceContext {
  /** The share's rules do not reach the picture being made. */
  notForThisPicture?: boolean;
  /** Formats a reset time; defaults to the local "HH:mm". */
  formatTime?: (at: Date) => string;
}

function localTime(at: Date): string {
  const hh = String(at.getHours()).padStart(2, "0");
  const mm = String(at.getMinutes()).padStart(2, "0");
  return `${hh}:${mm}`;
}

/** The state words beside an option: "Online", "Offline", "Paused",
 * "Limit reached, resets at 18:40", "Not for this picture". */
export function generatorStateWords(
  choice: Pick<GeneratorChoice, "state" | "resetsAt">,
  context: ChoiceContext = {},
): string {
  if (context.notForThisPicture) return "Not for this picture";
  switch (choice.state) {
    case "ONLINE":
      return "Online";
    case "OFFLINE":
      return "Offline";
    case "PAUSED":
      return "Paused";
    case "AT_LIMIT": {
      if (!choice.resetsAt) return "Limit reached";
      const format = context.formatTime ?? localTime;
      return `Limit reached, resets at ${format(new Date(choice.resetsAt))}`;
    }
  }
}

/** Whether the option may be chosen; the others are shown disabled. */
export function generatorUsable(
  choice: GeneratorChoice,
  context: ChoiceContext = {},
): boolean {
  return choice.state === "ONLINE" && !context.notForThisPicture;
}

/** Whether the dialog shows the choice at all: only with more than one. */
export function offersGeneratorChoice(
  choices: readonly GeneratorChoice[],
): boolean {
  return choices.length > 1;
}

/** The option chosen when the dialog opens: the share id, or null for the
 * caller's own generator. Own while it is online; otherwise the last choice
 * in the world while it is offered and usable; then the first usable share;
 * with none usable, the last choice if still offered, else the first share,
 * else the person's own. `usable` defaults to the choice's own state. */
export function defaultGeneratorChoice(
  choices: readonly GeneratorChoice[],
  remembered: string | null | undefined,
  usable: (choice: GeneratorChoice) => boolean = (c) => generatorUsable(c),
): string | null {
  const own = choices.find((c) => c.shareId === null);
  if (own && usable(own)) return null;
  if (remembered !== undefined) {
    const last = choices.find((c) => c.shareId === remembered);
    if (last && usable(last)) return last.shareId;
  }
  const first = choices.find(usable);
  if (first) return first.shareId;
  // Nothing usable (owner, 2026-12-22): open on the share the person last
  // chose, else the first share, so the dialog can say why it waits.
  if (remembered) {
    const last = choices.find((c) => c.shareId === remembered);
    if (last) return last.shareId;
  }
  return choices.find((c) => c.shareId !== null)?.shareId ?? null;
}

/**
 * Why the chosen generator cannot make this picture now, in the dialog's
 * words; null while it can. Owner, 2026-12-22: Generate stays offered while
 * a generator is listed, and this line explains the wait.
 */
export function unavailableReason(
  choice: GeneratorChoice,
  context: ChoiceContext = {},
): string | null {
  const sharer = sharerNameOf(choice);
  if (context.notForThisPicture) {
    return `${sharer ?? "This"}'s share does not cover this picture`;
  }
  switch (choice.state) {
    case "ONLINE":
      return null;
    case "OFFLINE":
      return sharer
        ? `${sharer}'s generator is offline`
        : "Your generator is offline";
    case "PAUSED":
      return sharer ? `Paused by ${sharer}` : "Paused";
    case "AT_LIMIT":
      return generatorStateWords(choice, context);
  }
}

/** OD1 (FR-050): the line under the prompt while a shared generator is
 * chosen; null for one's own. */
export function sharedGeneratorLine(
  choice: GeneratorChoice | null,
  sharerName: string | null,
): string | null {
  if (!choice || choice.shareId === null || !sharerName) return null;
  return `Made on ${sharerName}'s computer, which receives your description to draw it.`;
}

/** The sharer's name out of a shared choice's label ("Ada's generator"). */
export function sharerNameOf(choice: GeneratorChoice): string | null {
  if (choice.shareId === null) return null;
  const match = /^(.*)'s generator$/.exec(choice.label);
  return match ? match[1] : null;
}

/**
 * Whether a share's rules leave this picture out. "Their own characters'
 * portraits and tokens" reaches only an actor's portrait or token; which
 * actors are the asker's own is the server's to say, so a character that is
 * not theirs is refused there, not here.
 */
export function notForThisPicture(
  rules: Pick<ConnectionShareRules, "targets"> | undefined,
  target: Pick<ImageGenerationTarget, "kind" | "role">,
): boolean {
  if (!rules || rules.targets !== "OWN_CHARACTERS") return false;
  return !(
    target.kind === "ACTOR" &&
    (target.role === "portrait" || target.role === "token")
  );
}
