import { lazy } from "react";
import type { ComponentType, LazyExoticComponent } from "react";
import { retryImport } from "@thunderforge/ui/lazy-boundary/retryImport.ts";
import {
  FEATURE_AI_ASSISTANTS,
  FEATURE_DISCORD_COMPANION,
  FEATURE_DNDBEYOND_IMPORT,
  FEATURE_IMAGE_GENERATION,
} from "@/api/featureFlags";
import type { ShareableKind } from "@/api/connectionSharing";

/**
 * Spec 118 US9 (FR-131): what connections are for. The page draws a group
 * only while it holds a shown kind, in this order.
 */
export interface ConnectionGroup {
  id: "assistants" | "worker" | "accounts";
  label: string;
  /** One sentence on what the group's connections are for. */
  description: string;
}

export const CONNECTION_GROUPS: readonly ConnectionGroup[] = [
  {
    id: "assistants",
    label: "Assistants",
    description:
      "AI assistants that help you prepare, through the worlds you choose.",
  },
  {
    id: "worker",
    label: "AI worker",
    description:
      "A local AI suite on your own computer, doing the heavy work for you.",
  },
  {
    id: "accounts",
    label: "Accounts at other services",
    description:
      "Your accounts elsewhere, so ThunderForge can bring things in.",
  },
];

/**
 * What a kind keeps for the person (FR-130). A credential is write-only:
 * never shown again after it is saved (ADR-125).
 */
export type Holding = "identifier" | "credential" | "link";

export interface Held {
  kind: Holding;
  /** What exactly, in the person's words ("your D&D Beyond username"). */
  what: string;
}

/**
 * Spec 114 (data-model "ConnectionKind"), extended by spec 118 US9: every
 * kind of outside thing a person can connect to their account, in the order
 * the Connections page shows them within their group.
 *
 * The page decides what to show from this list alone (FR-014, FR-132):
 * adding a kind is one entry here and one panel beside this file, which
 * reports its status with `useReportConnection`. The menu, the welcome page
 * and the other kinds need no change (SC-006, SC-012).
 */
export interface ConnectionKind {
  /** The section's `id` and the address fragment. Unique. */
  anchor: string;
  /** The group it is shown under (FR-131). */
  group: ConnectionGroup["id"];
  /** The section heading. */
  title: string;
  /**
   * One sentence on what this kind does for the person. Never an AI running
   * a game: these assist a human Game Master (FR-015).
   */
  description: string;
  /** What it keeps for the person (FR-130). */
  holds: readonly Held[];
  /** The feature flag that offers this kind on an instance (FR-005). */
  flag: string;
  /**
   * The old address that redirects to this section (FR-007). A kind that
   * began on this page has none.
   */
  legacyPath?: string;
  /**
   * Spec 125 (FR-040): set when a connection of this kind may be shared
   * with a world. Its section then offers "Share with a world" on each
   * connection, and lists its shares. `kind` is the server's name for it.
   */
  shareable?: { kind: ShareableKind };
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
    group: "assistants",
    title: "AI assistants",
    description:
      "AI assistants you have connected act for you: they reach only the worlds you chose, and only what you may see there. One unused for 90 days is disconnected by itself.",
    holds: [{ kind: "link", what: "a link to each assistant you connect" }],
    flag: FEATURE_AI_ASSISTANTS,
    legacyPath: "/settings/assistants",
    Section: lazy(retryImport(() => import("./AssistantsSection"))),
  },
  {
    anchor: "local-ai",
    group: "worker",
    title: "Local AI suites",
    description:
      "Image generators on your own computer, for pictures of your characters, lore and scenes.",
    holds: [{ kind: "link", what: "a key for each generator you pair" }],
    flag: FEATURE_IMAGE_GENERATION,
    legacyPath: "/settings/local-ai",
    shareable: { kind: "LOCAL_AI" },
    Section: lazy(retryImport(() => import("./LocalAiSuitesSection"))),
  },
  {
    anchor: "dndbeyond",
    group: "accounts",
    title: "D&D Beyond",
    description:
      "Your D&D Beyond username, so you can bring a character in from its D&D Beyond link and resync it later.",
    holds: [
      { kind: "identifier", what: "your D&D Beyond username" },
      { kind: "credential", what: "your D&D Beyond sign-in, if you add it" },
    ],
    flag: FEATURE_DNDBEYOND_IMPORT,
    Section: lazy(retryImport(() => import("./DndBeyondSection"))),
  },
  {
    anchor: "discord",
    group: "accounts",
    title: "Discord",
    description:
      "Your Discord account, so the Discord companion can roll, join worlds and register them for you in Discord servers.",
    holds: [{ kind: "identifier", what: "your Discord account's id and name" }],
    flag: FEATURE_DISCORD_COMPANION,
    Section: lazy(retryImport(() => import("./DiscordSection"))),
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
