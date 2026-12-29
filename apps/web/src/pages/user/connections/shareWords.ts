import type {
  ConnectionShareRules,
  ShareTargets,
} from "@/api/connectionSharing";
import type {
  ImageGenerationState,
  ImageGenerationTargetKind,
} from "@/api/imageGeneration";

/** Spec 125: a share's rules, and its requests, in words. */

export const TARGET_WORDS: Record<ShareTargets, string> = {
  OWN_CHARACTERS: "Their own characters' portraits and tokens",
  WHAT_THEY_MAY_CHANGE: "Anything they may change in the world",
};

export function rulesInWords(rules: ConnectionShareRules): string {
  return [
    rules.runMode === "AT_ONCE" ? "Runs at once" : "Waits for your approval",
    rules.dailyCap === null ? "no daily limit" : `${rules.dailyCap} a day each`,
    TARGET_WORDS[rules.targets].toLowerCase(),
    rules.sharerFirst ? "your own pictures first" : "in turn with yours",
  ].join(" · ");
}

export const TARGET_KIND_WORDS: Record<ImageGenerationTargetKind, string> = {
  ACTOR: "character",
  LORE_ENTRY: "lore entry",
  WORLD: "world",
  SCENE: "scene",
  ACTOR_SHEET: "character's reference sheet",
  PLACE_VIEW: "view of a place",
};

export const REQUEST_STATE_WORDS: Record<ImageGenerationState, string> = {
  WAITING: "waiting",
  RUNNING: "being made",
  FINISHED: "made",
  ACCEPTED: "used",
  DISCARDED: "thrown away",
  EXPIRED: "expired",
  FAILED: "failed",
  TIMED_OUT: "timed out",
  CANCELLED: "cancelled",
  INTERRUPTED: "interrupted",
  DECLINED: "declined",
  LAPSED: "lapsed",
};
