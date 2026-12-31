import {
  GraphQLRequestError,
  postGraphQL,
  postGraphQLMultipart,
} from "@/api/graphqlClient";
import type {
  LoreCoverRecord,
  LoreEntryRecord,
  LoreKindFieldRecord,
  LoreKindRecord,
  LoreSecretsRecord,
  LoreCalendarRecord,
  LoreDateRecord,
  LorePinRecord,
  SessionRecapRecord,
  LoreSearchHitRecord,
  LoreImageAssetRecord,
  LoreLinkTargetRecord,
  LorePermissionRecord,
  LoreRevisionRecord,
} from "@/types/lore";
import type { ActorPermissionLevel } from "@/types/actor";
import { AI_ASSISTED_FIELDS } from "./aiAssisted";

const COVER_FIELDS = "assetId url thumbnailUrl focalX focalY";
const KIND_FIELDS = "key name builtIn fields { key label gmOnly }";
const INFOBOX_FIELDS = `kind { ${KIND_FIELDS} } rows { key label value html gmOnly retired }`;

const LORE_ENTRY_FIELDS = `
  id
  worldId
  title
  slug
  content
  renderedHtml
  currentRevisionId
  myPermissionLevel
  moderated
  moderationCaseId
  createdBy
  createdAt
  updatedAt
  parentId
  hidden
  tags
  dropCap
  kind
  dateStart { year month day }
  dateEnd { year month day }
  aliases { id alias }
  cover { ${COVER_FIELDS} }
  lead { assetId url thumbnailUrl caption }
  linkedFrom {
    id
    title
    slug
  }
`;

/**
 * uploadLoreImage sends `file` as an `Upload!` scalar, which requires the
 * GraphQL multipart request spec rather than a plain JSON body — mirrors
 * `api/assets.ts`'s `postGraphQLMultipart` for `uploadCanvasImage`.
 */

/** FR-001: every lore entry in the world, visible to any member. */
export function getWorldLoreEntries(
  worldId: string,
): Promise<LoreEntryRecord[]> {
  return postGraphQL<{ worldLoreEntries: LoreEntryRecord[] }>(
    `
      query WorldLoreEntries($worldId: UUID!) {
        worldLoreEntries(worldId: $worldId) {
          ${LORE_ENTRY_FIELDS}
        }
      }
    `,
    { worldId },
  ).then((data) => data.worldLoreEntries);
}

/** FR-014: the canonical detail-page lookup — `null` for a stale/missing slug. */
export function getLoreEntry(
  worldId: string,
  slug: string,
): Promise<LoreEntryRecord | null> {
  return postGraphQL<{ loreEntry: LoreEntryRecord | null }>(
    `
      query LoreEntry($worldId: UUID!, $slug: String!) {
        loreEntry(worldId: $worldId, slug: $slug) {
          ${LORE_ENTRY_FIELDS}
          ${AI_ASSISTED_FIELDS}
          infobox { ${INFOBOX_FIELDS} }
          mapPin { x y }
          lastCameUpIn { id number title }
        }
      }
    `,
    { worldId, slug },
  ).then((data) => data.loreEntry);
}

type CreateLoreEntryInput = {
  worldId: string;
  title: string;
  content?: string;
  /** Spec 105 (R4): a draft only the Game Master sees. */
  hidden?: boolean;
};

/**
 * Spec 105 (FR-008): the lore whose title or body contains `query`, as this
 * reader may see it, recently changed first, at most 50.
 */
export function searchLore(
  worldId: string,
  query: string,
): Promise<LoreSearchHitRecord[]> {
  return postGraphQL<{ searchLore: LoreSearchHitRecord[] }>(
    `
      query SearchLore($worldId: UUID!, $query: String!) {
        searchLore(worldId: $worldId, query: $query) {
          excerpt
          entry {
            id
            title
            tags
            hidden
            updatedAt
            cover { ${COVER_FIELDS} }
          }
        }
      }
    `,
    { worldId, query },
  ).then((data) => data.searchLore);
}

/** Spec 105 (R4): the Game Master hides an entry, or shows it again. */
export function setLoreEntryHidden(
  loreEntryId: string,
  hidden: boolean,
): Promise<{ id: string; hidden: boolean }> {
  return postGraphQL<{ setLoreEntryHidden: { id: string; hidden: boolean } }>(
    `
      mutation SetLoreEntryHidden($loreEntryId: UUID!, $hidden: Boolean!) {
        setLoreEntryHidden(loreEntryId: $loreEntryId, hidden: $hidden) {
          id
          hidden
        }
      }
    `,
    { loreEntryId, hidden },
  ).then((data) => data.setLoreEntryHidden);
}

/** DM-only (FR-002). */
export function createLoreEntry(
  input: CreateLoreEntryInput,
): Promise<LoreEntryRecord> {
  return postGraphQL<{ createLoreEntry: LoreEntryRecord }>(
    `
      mutation CreateLoreEntry($input: CreateLoreEntryInput!) {
        createLoreEntry(input: $input) {
          ${LORE_ENTRY_FIELDS}
        }
      }
    `,
    { input },
  ).then((data) => data.createLoreEntry);
}

type UpdateLoreEntryInput = {
  loreEntryId: string;
  title?: string;
  content?: string;
  /** REQUIRED whenever `content` is provided (FR-019). */
  expectedCurrentRevisionId?: string | null;
};

/**
 * Requires Editor or Owner effective permission (FR-003). When `content`
 * is provided, `expectedCurrentRevisionId` must be the revision id the
 * caller was editing against — a mismatch (someone else saved first) is
 * rejected outright with a "CONFLICT"-coded error (FR-019); the caller
 * must reload and retry, not silently overwrite.
 */
export function updateLoreEntry(
  input: UpdateLoreEntryInput,
): Promise<LoreEntryRecord> {
  return postGraphQL<{ updateLoreEntry: LoreEntryRecord }>(
    `
      mutation UpdateLoreEntry($input: UpdateLoreEntryInput!) {
        updateLoreEntry(input: $input) {
          ${LORE_ENTRY_FIELDS}
        }
      }
    `,
    { input },
  ).then((data) => data.updateLoreEntry);
}

/** Owner-level (entry-level, not DM-only) permission required (FR-021). */
export function deleteLoreEntry(loreEntryId: string): Promise<boolean> {
  return postGraphQL<{ deleteLoreEntry: boolean }>(
    `
      mutation DeleteLoreEntry($loreEntryId: UUID!) {
        deleteLoreEntry(loreEntryId: $loreEntryId)
      }
    `,
    { loreEntryId },
  ).then((data) => data.deleteLoreEntry);
}

/**
 * Spec 031 (FR-038): files an entry under `parentId`, or at the top level
 * when that is `null`.
 *
 * Rejected with `LORE_CYCLE` when the move would make the entry its own
 * ancestor — including the case no client can see coming, where two moves
 * are each legal alone and a loop together. Use `isLoreCycleRefusal` to tell
 * that refusal from a real failure.
 */
export function moveLoreEntry(
  loreEntryId: string,
  parentId: string | null,
): Promise<LoreEntryRecord> {
  return postGraphQL<{ moveLoreEntry: LoreEntryRecord }>(
    `
      mutation MoveLoreEntry($input: MoveLoreEntryInput!) {
        moveLoreEntry(input: $input) {
          ${LORE_ENTRY_FIELDS}
        }
      }
    `,
    { input: { loreEntryId, parentId } },
  ).then((data) => data.moveLoreEntry);
}

/** Whether a failed move was refused for being a loop rather than broken. */
export function isLoreCycleRefusal(err: unknown): boolean {
  return err instanceof GraphQLRequestError && err.hasCode("LORE_CYCLE");
}

/**
 * Spec 031 (FR-038): tags an entry. Returns the entry's whole tag set, so
 * the caller never has to guess what normalisation did to what it sent —
 * "Ancient Ruins" comes back as "ancient ruins".
 */
export function addLoreTag(
  loreEntryId: string,
  tag: string,
): Promise<string[]> {
  return postGraphQL<{ addLoreTag: string[] }>(
    `
      mutation AddLoreTag($input: LoreTagInput!) {
        addLoreTag(input: $input)
      }
    `,
    { input: { loreEntryId, tag } },
  ).then((data) => data.addLoreTag);
}

/** Idempotent: removing a tag that is not there is not an error. */
export function removeLoreTag(
  loreEntryId: string,
  tag: string,
): Promise<string[]> {
  return postGraphQL<{ removeLoreTag: string[] }>(
    `
      mutation RemoveLoreTag($input: LoreTagInput!) {
        removeLoreTag(input: $input)
      }
    `,
    { input: { loreEntryId, tag } },
  ).then((data) => data.removeLoreTag);
}

/** FR-007a: autocomplete candidates for the editor's `[[`-trigger popover. */
export function getLoreLinkTargets(
  worldId: string,
  prefix: string,
): Promise<LoreLinkTargetRecord[]> {
  return postGraphQL<{ loreLinkTargets: LoreLinkTargetRecord[] }>(
    `
      query LoreLinkTargets($worldId: UUID!, $prefix: String!) {
        loreLinkTargets(worldId: $worldId, prefix: $prefix) {
          id
          title
          kind
        }
      }
    `,
    { worldId, prefix },
  ).then((data) => data.loreLinkTargets);
}

/** FR-017: full revision history, newest first. */
export function getLoreEntryRevisions(
  loreEntryId: string,
): Promise<LoreRevisionRecord[]> {
  return postGraphQL<{ loreEntryRevisions: LoreRevisionRecord[] }>(
    `
      query LoreEntryRevisions($loreEntryId: UUID!) {
        loreEntryRevisions(loreEntryId: $loreEntryId) {
          id
          loreEntryId
          contentMarkdown
          renderedHtml
          authorId
          restoredFromRevisionId
          createdAt
          viaAssistant
        }
      }
    `,
    { loreEntryId },
  ).then((data) => data.loreEntryRevisions);
}

/** FR-018: appends a new revision recording the restore. */
export function restoreLoreRevision(
  revisionId: string,
): Promise<LoreEntryRecord> {
  return postGraphQL<{ restoreLoreRevision: LoreEntryRecord }>(
    `
      mutation RestoreLoreRevision($revisionId: UUID!) {
        restoreLoreRevision(revisionId: $revisionId) {
          ${LORE_ENTRY_FIELDS}
        }
      }
    `,
    { revisionId },
  ).then((data) => data.restoreLoreRevision);
}

/** DM-only (FR-003). Returns only explicit ownership-block rows. */
export function getLoreEntryPermissions(
  loreEntryId: string,
): Promise<LorePermissionRecord[]> {
  return postGraphQL<{ loreEntryPermissions: LorePermissionRecord[] }>(
    `
      query LoreEntryPermissions($loreEntryId: UUID!) {
        loreEntryPermissions(loreEntryId: $loreEntryId) {
          loreEntryId
          userId
          level
          updatedAt
        }
      }
    `,
    { loreEntryId },
  ).then((data) => data.loreEntryPermissions);
}

/** DM-only. UPSERT on (loreEntryId, userId). */
export function setLorePermission(
  loreEntryId: string,
  userId: string,
  level: ActorPermissionLevel,
): Promise<LorePermissionRecord> {
  return postGraphQL<{ setLorePermission: LorePermissionRecord }>(
    `
      mutation SetLorePermission($input: SetLorePermissionInput!) {
        setLorePermission(input: $input) {
          loreEntryId
          userId
          level
          updatedAt
        }
      }
    `,
    { input: { loreEntryId, userId, level } },
  ).then((data) => data.setLorePermission);
}

/** DM-only. Idempotent — reverts the member to default Viewer. */
export function removeLorePermission(
  loreEntryId: string,
  userId: string,
): Promise<boolean> {
  return postGraphQL<{ removeLorePermission: boolean }>(
    `
      mutation RemoveLorePermission($loreEntryId: UUID!, $userId: UUID!) {
        removeLorePermission(loreEntryId: $loreEntryId, userId: $userId)
      }
    `,
    { loreEntryId, userId },
  ).then((data) => data.removeLorePermission);
}

/**
 * FR-008/009/010: uploads `file` (a pasted/dropped image) to be
 * processed server-side (normalized rendition + thumbnail, both WebP)
 * and stored. Throws with a message suitable for direct display.
 */
export async function uploadLoreImage(
  loreEntryId: string,
  file: Blob,
): Promise<LoreImageAssetRecord> {
  const mutation = `
    mutation UploadLoreImage($loreEntryId: UUID!, $file: Upload!) {
      uploadLoreImage(loreEntryId: $loreEntryId, file: $file) {
        id
        loreEntryId
        url
        thumbnailUrl
        byteSize
        createdAt
      }
    }
  `;
  const data = await postGraphQLMultipart<{
    uploadLoreImage: LoreImageAssetRecord;
  }>(mutation, { loreEntryId }, file, "file");
  return data.uploadLoreImage;
}

export type LoreEntryImageryInput = {
  loreEntryId: string;
  /** Omit to keep; `null` takes the cover off. */
  coverAssetId?: string | null;
  coverFocalX?: number;
  coverFocalY?: number;
  /** Omit to keep; `null` takes the lead image off. */
  leadAssetId?: string | null;
  leadCaption?: string | null;
  dropCap?: boolean;
};

/**
 * Spec 108 (US1): an entry's cover and focal point, lead image and caption,
 * and drop cap, from images already uploaded to the entry.
 */
export function setLoreEntryImagery(
  input: LoreEntryImageryInput,
): Promise<LoreEntryRecord> {
  return postGraphQL<{ setLoreEntryImagery: LoreEntryRecord }>(
    `
      mutation SetLoreEntryImagery($input: LoreEntryImageryInput!) {
        setLoreEntryImagery(input: $input) {
          ${LORE_ENTRY_FIELDS}
        }
      }
    `,
    { input },
  ).then((data) => data.setLoreEntryImagery);
}

/** Spec 108 (US2): one other name a link may use for an entry. */
export type LoreAliasRecord = { id: string; alias: string };

export function addLoreAlias(
  loreEntryId: string,
  alias: string,
): Promise<LoreAliasRecord> {
  return postGraphQL<{ addLoreAlias: LoreAliasRecord }>(
    `
      mutation AddLoreAlias($loreEntryId: UUID!, $alias: String!) {
        addLoreAlias(loreEntryId: $loreEntryId, alias: $alias) { id alias }
      }
    `,
    { loreEntryId, alias },
  ).then((data) => data.addLoreAlias);
}

export function removeLoreAlias(aliasId: string): Promise<boolean> {
  return postGraphQL<{ removeLoreAlias: boolean }>(
    `
      mutation RemoveLoreAlias($aliasId: UUID!) {
        removeLoreAlias(aliasId: $aliasId)
      }
    `,
    { aliasId },
  ).then((data) => data.removeLoreAlias);
}

export type LoreLinkPreviewRecord = {
  loreEntryId: string;
  title: string;
  excerpt: string;
  cover: LoreCoverRecord | null;
};

/** Spec 108 (FR-017): what a link shows before it is followed. */
export function getLoreLinkPreview(
  worldId: string,
  loreEntryId: string,
): Promise<LoreLinkPreviewRecord | null> {
  return postGraphQL<{ loreLinkPreview: LoreLinkPreviewRecord | null }>(
    `
      query LoreLinkPreview($worldId: UUID!, $loreEntryId: UUID!) {
        loreLinkPreview(worldId: $worldId, loreEntryId: $loreEntryId) {
          loreEntryId
          title
          excerpt
          cover { ${COVER_FIELDS} }
        }
      }
    `,
    { worldId, loreEntryId },
  ).then((data) => data.loreLinkPreview);
}

type UpkeepEntry = Pick<
  LoreEntryRecord,
  "id" | "title" | "hidden" | "updatedAt"
>;

export type LoreUpkeepRecord = {
  wanted: { title: string; askedBy: UpkeepEntry[] }[];
  orphans: UpkeepEntry[];
  staleDrafts: UpkeepEntry[];
  duplicateTitles: { title: string; entries: UpkeepEntry[] }[];
};

/** Spec 108 (FR-014, FR-019): what the world's lore needs. Game Master only. */
export function getLoreUpkeep(worldId: string): Promise<LoreUpkeepRecord> {
  const entry = "id title hidden updatedAt";
  return postGraphQL<{ loreUpkeep: LoreUpkeepRecord }>(
    `
      query LoreUpkeep($worldId: UUID!) {
        loreUpkeep(worldId: $worldId) {
          wanted { title askedBy { ${entry} } }
          orphans { ${entry} }
          staleDrafts { ${entry} }
          duplicateTitles { title entries { ${entry} } }
        }
      }
    `,
    { worldId },
  ).then((data) => data.loreUpkeep);
}

export type LoreMentionRecord = {
  sourceEntry: Pick<LoreEntryRecord, "id" | "title">;
  occurrence: number;
  sentence: string;
  expectedRevisionId: string | null;
};

/** Spec 108 (FR-016): entries naming this one without linking. */
export function getLoreUnlinkedMentions(
  loreEntryId: string,
): Promise<LoreMentionRecord[]> {
  return postGraphQL<{ loreUnlinkedMentions: LoreMentionRecord[] }>(
    `
      query LoreUnlinkedMentions($loreEntryId: UUID!) {
        loreUnlinkedMentions(loreEntryId: $loreEntryId) {
          sourceEntry { id title }
          occurrence
          sentence
          expectedRevisionId
        }
      }
    `,
    { loreEntryId },
  ).then((data) => data.loreUnlinkedMentions);
}

/** Spec 108 (FR-016): one mention made a link, as a revision of its entry. */
export function linkLoreMention(input: {
  sourceEntryId: string;
  targetEntryId: string;
  occurrence: number;
  expectedCurrentRevisionId: string | null;
}): Promise<{ id: string }> {
  return postGraphQL<{ linkLoreMention: { id: string } }>(
    `
      mutation LinkLoreMention($input: LinkLoreMentionInput!) {
        linkLoreMention(input: $input) { id }
      }
    `,
    { input },
  ).then((data) => data.linkLoreMention);
}

/** Spec 108 (US3): the kinds of entry a world may use. */
export function getWorldLoreKinds(worldId: string): Promise<LoreKindRecord[]> {
  return postGraphQL<{ worldLoreKinds: LoreKindRecord[] }>(
    `
      query WorldLoreKinds($worldId: UUID!) {
        worldLoreKinds(worldId: $worldId) { ${KIND_FIELDS} }
      }
    `,
    { worldId },
  ).then((data) => data.worldLoreKinds);
}

/** Spec 132: every entry's title and kind, to offer some of them by name. */
export function getLoreTitles(
  worldId: string,
): Promise<Pick<LoreEntryRecord, "id" | "title" | "kind">[]> {
  return postGraphQL<{
    worldLoreEntries: Pick<LoreEntryRecord, "id" | "title" | "kind">[];
  }>(
    `
      query LoreTitles($worldId: UUID!) {
        worldLoreEntries(worldId: $worldId) { id title kind }
      }
    `,
    { worldId },
  ).then((data) => data.worldLoreEntries);
}

/** Spec 108 (US3): every entry's infobox, for a kind's index. */
export function getLoreKindIndex(
  worldId: string,
): Promise<Pick<LoreEntryRecord, "id" | "title" | "kind" | "infobox">[]> {
  return postGraphQL<{
    worldLoreEntries: Pick<
      LoreEntryRecord,
      "id" | "title" | "kind" | "infobox"
    >[];
  }>(
    `
      query LoreKindIndex($worldId: UUID!) {
        worldLoreEntries(worldId: $worldId) {
          id title kind
          infobox { rows { key label value html gmOnly retired } }
        }
      }
    `,
    { worldId },
  ).then((data) => data.worldLoreEntries);
}

export function setLoreEntryKind(input: {
  loreEntryId: string;
  kind: string | null;
  values: { key: string; value: string }[];
}): Promise<LoreEntryRecord> {
  return postGraphQL<{ setLoreEntryKind: LoreEntryRecord }>(
    `
      mutation SetLoreEntryKind($input: SetLoreEntryKindInput!) {
        setLoreEntryKind(input: $input) {
          ${LORE_ENTRY_FIELDS}
          infobox { ${INFOBOX_FIELDS} }
        }
      }
    `,
    { input },
  ).then((data) => data.setLoreEntryKind);
}

export function createLoreKind(
  worldId: string,
  name: string,
  fields: LoreKindFieldRecord[],
): Promise<LoreKindRecord> {
  return postGraphQL<{ createLoreKind: LoreKindRecord }>(
    `
      mutation CreateLoreKind($worldId: UUID!, $name: String!, $fields: [LoreKindFieldInput!]!) {
        createLoreKind(worldId: $worldId, name: $name, fields: $fields) { ${KIND_FIELDS} }
      }
    `,
    { worldId, name, fields },
  ).then((data) => data.createLoreKind);
}

export function updateLoreKind(
  id: string,
  change: { name?: string; fields?: LoreKindFieldRecord[] },
): Promise<LoreKindRecord> {
  return postGraphQL<{ updateLoreKind: LoreKindRecord }>(
    `
      mutation UpdateLoreKind($id: UUID!, $name: String, $fields: [LoreKindFieldInput!]) {
        updateLoreKind(id: $id, name: $name, fields: $fields) { ${KIND_FIELDS} }
      }
    `,
    { id, ...change },
  ).then((data) => data.updateLoreKind);
}

export function deleteLoreKind(id: string): Promise<boolean> {
  return postGraphQL<{ deleteLoreKind: boolean }>(
    `mutation DeleteLoreKind($id: UUID!) { deleteLoreKind(id: $id) }`,
    { id },
  ).then((data) => data.deleteLoreKind);
}

const SECRETS_FIELDS = `
  secrets { key excerpt reveals { id toActorId toActorLabel createdAt } }
  log { secretKey action toActorLabel at }
`;

/** Spec 108 (US4): an entry's secrets and who has seen them. Game Master. */
export function getLoreSecrets(
  loreEntryId: string,
): Promise<LoreSecretsRecord> {
  return postGraphQL<{ loreSecrets: LoreSecretsRecord }>(
    `
      query LoreSecrets($loreEntryId: UUID!) {
        loreSecrets(loreEntryId: $loreEntryId) { ${SECRETS_FIELDS} }
      }
    `,
    { loreEntryId },
  ).then((data) => data.loreSecrets);
}

export function revealLoreSecret(
  loreEntryId: string,
  secretKey: string,
  toActorIds: string[],
): Promise<LoreSecretsRecord> {
  return postGraphQL<{ revealLoreSecret: LoreSecretsRecord }>(
    `
      mutation RevealLoreSecret($loreEntryId: UUID!, $secretKey: String!, $toActorIds: [UUID!]) {
        revealLoreSecret(loreEntryId: $loreEntryId, secretKey: $secretKey, toActorIds: $toActorIds) {
          ${SECRETS_FIELDS}
        }
      }
    `,
    { loreEntryId, secretKey, toActorIds },
  ).then((data) => data.revealLoreSecret);
}

export type LoreNoteRecord = { body: string; updatedAt: string };

/** Spec 108 (FR-029): the caller's own note on an entry. */
export function getMyLoreNote(
  loreEntryId: string,
): Promise<LoreNoteRecord | null> {
  return postGraphQL<{ myLoreNote: LoreNoteRecord | null }>(
    `
      query MyLoreNote($loreEntryId: UUID!) {
        myLoreNote(loreEntryId: $loreEntryId) { body updatedAt }
      }
    `,
    { loreEntryId },
  ).then((data) => data.myLoreNote);
}

export function setMyLoreNote(
  loreEntryId: string,
  body: string,
): Promise<LoreNoteRecord | null> {
  return postGraphQL<{ setMyLoreNote: LoreNoteRecord | null }>(
    `
      mutation SetMyLoreNote($loreEntryId: UUID!, $body: String!) {
        setMyLoreNote(loreEntryId: $loreEntryId, body: $body) { body updatedAt }
      }
    `,
    { loreEntryId, body },
  ).then((data) => data.setMyLoreNote);
}

const CALENDAR_FIELDS =
  "id isDefault months { name days } eras { name startYear }";

/** Spec 108 (US5): the world's calendar, or the plain one. */
export function getWorldCalendar(worldId: string): Promise<LoreCalendarRecord> {
  return postGraphQL<{ worldCalendar: LoreCalendarRecord }>(
    `query WorldCalendar($worldId: UUID!) { worldCalendar(worldId: $worldId) { ${CALENDAR_FIELDS} } }`,
    { worldId },
  ).then((data) => data.worldCalendar);
}

export function setWorldCalendar(
  worldId: string,
  input: Pick<LoreCalendarRecord, "months" | "eras">,
): Promise<LoreCalendarRecord> {
  return postGraphQL<{ setWorldCalendar: LoreCalendarRecord }>(
    `
      mutation SetWorldCalendar($worldId: UUID!, $input: CalendarInput!) {
        setWorldCalendar(worldId: $worldId, input: $input) { ${CALENDAR_FIELDS} }
      }
    `,
    { worldId, input },
  ).then((data) => data.setWorldCalendar);
}

export function setLoreEntryDate(
  loreEntryId: string,
  start: LoreDateRecord | null,
  end: LoreDateRecord | null,
): Promise<LoreEntryRecord> {
  return postGraphQL<{ setLoreEntryDate: LoreEntryRecord }>(
    `
      mutation SetLoreEntryDate($loreEntryId: UUID!, $start: LoreDateInput, $end: LoreDateInput) {
        setLoreEntryDate(loreEntryId: $loreEntryId, start: $start, end: $end) {
          id dateStart { year month day } dateEnd { year month day }
        }
      }
    `,
    { loreEntryId, start, end },
  ).then((data) => data.setLoreEntryDate);
}

/** Spec 108 (US5): entries pinned to the world's map, as the reader sees them. */
export function getWorldLorePins(worldId: string): Promise<LorePinRecord[]> {
  return postGraphQL<{ worldLorePins: LorePinRecord[] }>(
    `query WorldLorePins($worldId: UUID!) { worldLorePins(worldId: $worldId) { loreEntryId title x y } }`,
    { worldId },
  ).then((data) => data.worldLorePins);
}

export function setLoreMapPin(
  loreEntryId: string,
  x: number,
  y: number,
): Promise<{ x: number; y: number }> {
  return postGraphQL<{ setLoreMapPin: { mapPin: { x: number; y: number } } }>(
    `
      mutation SetLoreMapPin($loreEntryId: UUID!, $x: Float!, $y: Float!) {
        setLoreMapPin(loreEntryId: $loreEntryId, x: $x, y: $y) { id mapPin { x y } }
      }
    `,
    { loreEntryId, x, y },
  ).then((data) => data.setLoreMapPin.mapPin);
}

export function removeLoreMapPin(loreEntryId: string): Promise<boolean> {
  return postGraphQL<{ removeLoreMapPin: boolean }>(
    `mutation RemoveLoreMapPin($loreEntryId: UUID!) { removeLoreMapPin(loreEntryId: $loreEntryId) }`,
    { loreEntryId },
  ).then((data) => data.removeLoreMapPin);
}

const RECAP_FIELDS = "id number title playedOn body bodyHtml";

/** Spec 108 (US5): the world's session recaps, the latest first. */
export function getWorldSessionRecaps(
  worldId: string,
): Promise<SessionRecapRecord[]> {
  return postGraphQL<{ worldSessionRecaps: SessionRecapRecord[] }>(
    `query WorldSessionRecaps($worldId: UUID!) { worldSessionRecaps(worldId: $worldId) { ${RECAP_FIELDS} } }`,
    { worldId },
  ).then((data) => data.worldSessionRecaps);
}

type RecapDraft = { title: string; body: string; playedOn: string | null };

export function createSessionRecap(
  worldId: string,
  draft: RecapDraft,
): Promise<SessionRecapRecord> {
  return postGraphQL<{ createSessionRecap: SessionRecapRecord }>(
    `
      mutation CreateSessionRecap($worldId: UUID!, $title: String!, $body: String!, $playedOn: NaiveDate) {
        createSessionRecap(worldId: $worldId, title: $title, body: $body, playedOn: $playedOn) { ${RECAP_FIELDS} }
      }
    `,
    { worldId, ...draft },
  ).then((data) => data.createSessionRecap);
}

export function updateSessionRecap(
  id: string,
  draft: RecapDraft,
): Promise<SessionRecapRecord> {
  return postGraphQL<{ updateSessionRecap: SessionRecapRecord }>(
    `
      mutation UpdateSessionRecap($id: UUID!, $title: String!, $body: String!, $playedOn: NaiveDate) {
        updateSessionRecap(id: $id, title: $title, body: $body, playedOn: $playedOn) { ${RECAP_FIELDS} }
      }
    `,
    { id, ...draft },
  ).then((data) => data.updateSessionRecap);
}

export function deleteSessionRecap(id: string): Promise<boolean> {
  return postGraphQL<{ deleteSessionRecap: boolean }>(
    `mutation DeleteSessionRecap($id: UUID!) { deleteSessionRecap(id: $id) }`,
    { id },
  ).then((data) => data.deleteSessionRecap);
}
