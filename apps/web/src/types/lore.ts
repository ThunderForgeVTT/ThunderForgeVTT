import type { ActorPermissionLevel } from "@/types/actor";
import type { AiAssistedTagData } from "@thunderforge/ui/ai-assisted-label.ts";

export type LoreLinkSourceRecord = {
  id: string;
  title: string;
  slug: string;
};

/** Spec 108 (US1): an entry's cover and the point every crop keeps. */
export type LoreCoverRecord = {
  assetId: string;
  url: string;
  thumbnailUrl: string;
  /** 0 (left) to 1 (right). */
  focalX: number;
  /** 0 (top) to 1 (bottom). */
  focalY: number;
};

/** Spec 108 (US1): the image beside the opening paragraph. */
export type LoreLeadRecord = {
  assetId: string;
  url: string;
  thumbnailUrl: string;
  caption: string | null;
};

export type LoreEntryRecord = {
  /** Spec 107: on the detail read only. */
  aiAssisted?: AiAssistedTagData | null;
  id: string;
  worldId: string;
  title: string;
  slug: string;
  content: string;
  renderedHtml: string;
  currentRevisionId: string | null;
  myPermissionLevel: ActorPermissionLevel;
  moderated: boolean;
  moderationCaseId: string | null;
  createdBy: string;
  createdAt: string;
  updatedAt: string;
  /** Spec 031 (FR-038): the entry this one files under, `null` at the top
   * level. An id and not a slug: the tree outlives the URL scheme. */
  parentId: string | null;
  /** Spec 031 (FR-038): normalised, alphabetical. Empty on a moderated
   * placeholder, which carries no real content to label. */
  tags: string[];
  /** FR-006: every lore entry whose body currently links to this one. */
  linkedFrom: LoreLinkSourceRecord[];
  /** Spec 105 (R4): hidden from players unless shown to them. Only someone
   * who may see a hidden entry ever receives one. */
  hidden?: boolean;
  /** Spec 108 (US1). */
  cover?: LoreCoverRecord | null;
  lead?: LoreLeadRecord | null;
  dropCap?: boolean;
  /** Spec 108 (FR-015): other names links may use. */
  aliases?: { id: string; alias: string }[];
  /** Spec 108 (US3): a built-in kind's key or a custom kind's id. */
  kind?: string | null;
  /** Spec 108 (US3): only on the entry's own page and the kind index. */
  infobox?: LoreInfoboxRecord | null;
  /** Spec 108 (US5): when it happened on the world's calendar. */
  dateStart?: LoreDateRecord | null;
  dateEnd?: LoreDateRecord | null;
  /** Spec 108 (US5): only on the entry's own page. */
  mapPin?: { x: number; y: number } | null;
  /** Spec 108 (US5): the latest session recap that linked this entry. */
  lastCameUpIn?: { id: string; number: number; title: string } | null;
};

export type SessionRecapRecord = {
  id: string;
  number: number;
  title: string;
  /** YYYY-MM-DD, the day it was played. */
  playedOn: string | null;
  body: string;
  bodyHtml: string;
};

export type LoreDateRecord = {
  year: number;
  month: number | null;
  day: number | null;
};

export type LoreCalendarRecord = {
  id: string;
  isDefault: boolean;
  months: { name: string; days: number }[];
  eras: { name: string; startYear: number }[];
};

export type LorePinRecord = {
  loreEntryId: string;
  title: string;
  x: number;
  y: number;
};

export type LoreKindFieldRecord = {
  key: string;
  label: string;
  gmOnly: boolean;
};

export type LoreKindRecord = {
  key: string;
  name: string;
  builtIn: boolean;
  fields: LoreKindFieldRecord[];
};

export type LoreInfoboxRecord = {
  kind?: LoreKindRecord;
  rows: {
    key: string;
    label: string;
    value: string;
    html: string;
    gmOnly: boolean;
    retired: boolean;
  }[];
};

export type LoreSecretsRecord = {
  secrets: {
    key: string;
    excerpt: string;
    reveals: {
      id: string;
      toActorId: string | null;
      toActorLabel: string | null;
      createdAt: string;
    }[];
  }[];
  log: {
    secretKey: string;
    action: "reveal" | "withdraw";
    toActorLabel: string | null;
    at: string;
  }[];
};

/** Spec 105 (FR-008): one search result, with plain text around the match. */
export type LoreSearchHitRecord = {
  entry: LoreEntryRecord;
  excerpt: string;
};

export type LoreRevisionRecord = {
  /** Spec 107: made by an assistant's write. */
  viaAssistant?: boolean;
  id: string;
  loreEntryId: string;
  contentMarkdown: string;
  renderedHtml: string;
  authorId: string;
  restoredFromRevisionId: string | null;
  createdAt: string;
};

export type LorePermissionRecord = {
  loreEntryId: string;
  userId: string;
  level: ActorPermissionLevel;
  updatedAt: string;
};

export type LoreImageAssetRecord = {
  id: string;
  loreEntryId: string;
  url: string;
  thumbnailUrl: string;
  byteSize: number;
  createdAt: string;
};

/** Spec 025 (T002): widened to the full set the backend actually returns.
 * `ITEM` has been returned by `lore_link_targets_impl` since spec 013 but was
 * never added here, so item candidates were mislabelled in the `[[`
 * autocomplete; `ABILITY` is added by spec 025. Keep this in sync with
 * `GraphQLLoreLinkTargetKind` (crates/thunderforge-server/src/graphql/queries/lore.rs). */
export type LoreLinkTargetKind =
  | "LORE_ENTRY"
  | "ACTOR"
  | "ITEM"
  | "ABILITY"
  | "SCENE"
  | "OBJECTIVE";

export type LoreLinkTargetRecord = {
  id: string;
  title: string;
  kind: LoreLinkTargetKind;
};
