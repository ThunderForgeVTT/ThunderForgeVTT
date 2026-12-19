/**
 * Spec 048: bringing a character in from a sheet
 * (contracts/graphql-sheet-import.md). The browser reads the sheet and asks
 * for a plan; nothing is uploaded until the player applies it, and the
 * server reads the file again and refuses unless its plan is the same one.
 */
import { postGraphQL, postGraphQLMultipart } from "@/api/graphqlClient";

export type FieldCertainty = "READ" | "UNCERTAIN" | "UNREAD" | "CORRECTED";
export type ContentResolution =
  | "WORLD"
  | "STAGED_EXISTING"
  | "STAGED_NEW"
  | "DIFFERS";

export interface SheetSource {
  page: number;
  x0: number;
  y0: number;
  x1: number;
  y1: number;
  text: string;
}

export interface SheetFieldChange {
  path: string;
  target: string;
  old: unknown;
  new: unknown;
  certainty: FieldCertainty;
  reason: string | null;
  source: SheetSource | null;
  playState: boolean;
}

export interface SheetContentChange {
  kind: string;
  name: string;
  resolution: ContentResolution;
  worldId: string | null;
  stagedId: string | null;
  removed: boolean;
  /** On a re-import: on the sheet and linked already. */
  linked: boolean;
  /** How the actor has it, as the sheet says; null is "not said". */
  link: SheetContentLink;
  /** What the piece itself is: a spell's range, an item's weight each. */
  fields: Record<string, unknown>;
}

export interface SheetContentLink {
  prepared: boolean | null;
  uses: number | null;
  recharge: string | null;
  quantity: number | null;
  attuned: boolean | null;
  equipped: boolean | null;
  choice: string | null;
  grantedBy: string[];
  /**
   * Spec 122: the piece as this character's sheet prints it (its choices'
   * text, its own numbers), kept with the link.
   */
  details?: string | null;
  /** Spec 122: the character's own attack numbers, kept with the link. */
  attack?: Record<string, unknown> | null;
}

export interface SheetUnmapped {
  path: string;
  value: unknown;
  goesTo: string;
}

/** A derived number the sheet prints that the rules disagree with. */
export interface SheetCrossCheck {
  path: string;
  sheet: unknown;
  derived: unknown;
}

/** Re-import: a value in play kept unless named in `overwritePlayState`. */
export interface SheetKeptInPlay {
  target: string;
  current: unknown;
  sheet: unknown;
}

export interface SheetImportPlan {
  readerId: string;
  readerVersion: string;
  fields: SheetFieldChange[];
  content: SheetContentChange[];
  unmapped: SheetUnmapped[];
  crossChecks: SheetCrossCheck[];
  keptInPlay: SheetKeptInPlay[];
  /** Spec 120: on a re-import, every play-state target the system declares. */
  playStateTargets: string[];
  isReimport: boolean;
  planHash: string;
}

export interface UserSummary {
  id: string;
  username: string;
  displayName: string;
}

export interface ActorImportRecord {
  id: string;
  kind: "import" | "rollback";
  appliedAt: string;
  appliedBy: UserSummary;
  versionNo: number | null;
  restoredFrom: string | null;
  correctedFields: string[];
  fileAvailable: boolean;
  versionId: string | null;
}

/** Corrections are a map of the reading's neutral path to the value. */
export type SheetCorrections = Record<string, unknown>;

const PLAN_FIELDS = `
  readerId
  readerVersion
  fields {
    path
    target
    old
    new
    certainty
    reason
    source { page x0 y0 x1 y1 text }
    playState
  }
  content {
    kind name resolution worldId stagedId removed linked fields
    link {
      prepared uses recharge quantity attuned equipped choice grantedBy details
      attack
    }
  }
  unmapped { path value goesTo }
  crossChecks { path sheet derived }
  keptInPlay { target current sheet }
  playStateTargets
  isReimport
  planHash
`;

const RECORD_FIELDS = `
  id
  kind
  appliedAt
  appliedBy { id username displayName }
  versionNo
  restoredFrom
  correctedFields
  fileAvailable
  versionId
`;

/** The plan for `reading` on the actor. Writes nothing. */
export function getSheetImportPreview(
  actorId: string,
  reading: unknown,
  corrections: SheetCorrections = {},
): Promise<SheetImportPlan> {
  return postGraphQL<{ sheetImportPreview: SheetImportPlan }>(
    `
      query SheetImportPreview($actorId: UUID!, $reading: JSON!, $corrections: JSON) {
        sheetImportPreview(actorId: $actorId, reading: $reading, corrections: $corrections) {
          ${PLAN_FIELDS}
        }
      }
    `,
    { actorId, reading, corrections },
  ).then((data) => data.sheetImportPreview);
}

/** The actor's imports and rollbacks, newest first. */
export function getActorImports(actorId: string): Promise<ActorImportRecord[]> {
  return postGraphQL<{ actorImports: ActorImportRecord[] }>(
    `
      query ActorImports($actorId: UUID!) {
        actorImports(actorId: $actorId) {
          ${RECORD_FIELDS}
        }
      }
    `,
    { actorId },
  ).then((data) => data.actorImports);
}

export interface ApplySheetImportInput {
  actorId: string;
  file: Blob;
  corrections: SheetCorrections;
  overwritePlayState: string[];
  planHash: string;
  onProgress?: (sent: number, total: number) => void;
}

/** Upload the sheet and apply the reviewed plan. */
export function applySheetImport({
  actorId,
  file,
  corrections,
  overwritePlayState,
  planHash,
  onProgress,
}: ApplySheetImportInput): Promise<ActorImportRecord> {
  return postGraphQLMultipart<{ applySheetImport: ActorImportRecord }>(
    `
      mutation ApplySheetImport(
        $actorId: UUID!
        $file: Upload!
        $corrections: JSON
        $overwritePlayState: [String!]
        $planHash: String!
      ) {
        applySheetImport(
          actorId: $actorId
          file: $file
          corrections: $corrections
          overwritePlayState: $overwritePlayState
          planHash: $planHash
        ) {
          ${RECORD_FIELDS}
        }
      }
    `,
    { actorId, corrections, overwritePlayState, planHash },
    file,
    "file",
    { onUploadProgress: onProgress },
  ).then((data) => data.applySheetImport);
}

/**
 * Roll the actor back to before `toImportId`. The world's GM only; the
 * values in play keep what the table has now.
 */
export function rollBackActor(
  actorId: string,
  toImportId: string,
): Promise<ActorImportRecord> {
  return postGraphQL<{ rollBackActor: ActorImportRecord }>(
    `
      mutation RollBackActor($actorId: UUID!, $toImportId: UUID!) {
        rollBackActor(actorId: $actorId, toImportId: $toImportId) {
          ${RECORD_FIELDS}
        }
      }
    `,
    { actorId, toImportId },
  ).then((data) => data.rollBackActor);
}

/** Where the owner and the GM download a version's file. */
export function sheetFileUrl(versionId: string): string {
  return `/api/sheet-imports/${encodeURIComponent(versionId)}/file`;
}

export type StagedState = "PENDING" | "ACCEPTED" | "DECLINED";

/** An actor's link to a piece the world does not hold yet. */
export interface ActorStagedLink {
  id: string;
  stagedId: string;
  /** A vocabulary type, or `item`. */
  kind: string;
  name: string;
  state: StagedState;
}

/** The actor's links to staged pieces, which the play reads withhold. */
export function getActorStagedLinks(
  actorId: string,
): Promise<ActorStagedLink[]> {
  return postGraphQL<{ actorStagedLinks: ActorStagedLink[] }>(
    `
      query ActorStagedLinks($actorId: UUID!) {
        actorStagedLinks(actorId: $actorId) { id stagedId kind name state }
      }
    `,
    { actorId },
  ).then((data) => data.actorStagedLinks);
}
