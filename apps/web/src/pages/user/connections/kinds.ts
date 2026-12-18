import { lazy } from "react";
import type { ComponentType, LazyExoticComponent } from "react";
import { retryImport } from "@thunderforge/ui/lazy-boundary/retryImport.ts";
import {
  FEATURE_AI_ASSISTANTS,
  FEATURE_DNDBEYOND_IMPORT,
  FEATURE_IMAGE_GENERATION,
} from "@/api/featureFlags";

/**
 * Spec 114 (data-model "ConnectionKind"): every kind of outside thing a
 * person can connect to their account, in the order the Connections page
 * shows them.
 *
 * The page decides what to show from this list alone (FR-014): adding a kind
 * is one entry here and one section component beside this file. The menu,
 * the welcome page and the other sections need no change (SC-006).
 */
export interface ConnectionKind {
  /** The section's `id` and the address fragment. Unique. */
  anchor: string;
  /** The section heading. */
  title: string;
  /**
   * One sentence on what this kind does for the person. Never an AI running
   * a game: these assist a human Game Master (FR-015).
   */
  description: string;
  /** The feature flag that offers this kind on an instance (FR-005). */
  flag: string;
  /**
   * The old address that redirects to this section (FR-007). A kind that
   * began on this page has none.
   */
  legacyPath?: string;
  /**
   * Lists, makes (where this kind is made here) and disconnects connections
   * of the kind. Lazy, so a hidden kind loads no code and fetches nothing
   * (FR-017).
   */
  Section: LazyExoticComponent<ComponentType>;
}

export const CONNECTION_KINDS: readonly ConnectionKind[] = [
  {
    anchor: "assistants",
    title: "Assistants",
    description:
      "AI assistants you have connected act for you: they reach only the worlds you chose, and only what you may see there. One unused for 90 days is disconnected by itself.",
    flag: FEATURE_AI_ASSISTANTS,
    legacyPath: "/settings/assistants",
    Section: lazy(retryImport(() => import("./AssistantsSection"))),
  },
  {
    anchor: "local-ai",
    title: "Local AI suites",
    description:
      "Image generators on your own computer, for pictures of your characters, lore and scenes.",
    flag: FEATURE_IMAGE_GENERATION,
    legacyPath: "/settings/local-ai",
    Section: lazy(retryImport(() => import("./LocalAiSuitesSection"))),
  },
  {
    anchor: "dndbeyond",
    title: "D&D Beyond",
    description:
      "Your D&D Beyond username, so you can bring a character in from its D&D Beyond link and resync it later.",
    flag: FEATURE_DNDBEYOND_IMPORT,
    Section: lazy(retryImport(() => import("./DndBeyondSection"))),
  },
];

/** The kind an address fragment (`#local-ai` or `local-ai`) names, if any. */
export function kindForAnchor(hash: string): ConnectionKind | null {
  const anchor = hash.startsWith("#") ? hash.slice(1) : hash;
  if (anchor === "") return null;
  return CONNECTION_KINDS.find((kind) => kind.anchor === anchor) ?? null;
}

/** The Connections page's address for a kind's section. */
export function connectionsHref(kind: Pick<ConnectionKind, "anchor">): string {
  return `/settings/connections#${kind.anchor}`;
}
