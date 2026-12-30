import { postGraphQL } from "@/api/graphqlClient";
import type {
  DepictedAs,
  PictureReferenceInput,
} from "@/api/pictureReferences";

/** Spec 116: what a model does with "leave out" text. */
export type NegativePromptSupport = "HONOURED" | "IGNORED" | "UNKNOWN";

/** Spec 129: whether a generator can paint from reference pictures;
 * UNKNOWN when it has not said, which counts as no. */
export type ReferenceSupport = "SUPPORTED" | "UNSUPPORTED" | "UNKNOWN";

/**
 * Spec 112: pictures made on a person's own local AI suite, and the keys
 * that connect it. The only file of this feature that talks to GraphQL;
 * components use `useImageGeneration` and `useLocalAiKeys`.
 */

export type ImageGenerationTargetKind =
  | "LORE_ENTRY"
  | "ACTOR"
  | "WORLD"
  | "SCENE"
  /** Spec 129: a character's reference sheet, by actor. */
  | "ACTOR_SHEET"
  /** Spec 129: one of a location's views, by view. */
  | "PLACE_VIEW";
export type ImageShape = "SQUARE" | "PORTRAIT" | "LANDSCAPE" | "WIDE";
export type ImageGenerationState =
  | "WAITING"
  | "RUNNING"
  | "FINISHED"
  | "ACCEPTED"
  | "DISCARDED"
  | "EXPIRED"
  | "FAILED"
  | "TIMED_OUT"
  | "CANCELLED"
  | "INTERRUPTED"
  /** Spec 125: the sharer declined the request. */
  | "DECLINED"
  /** Spec 125: the request waited 24 hours for the sharer's decision. */
  | "LAPSED";

export const FINAL_STATES: readonly ImageGenerationState[] = [
  "ACCEPTED",
  "DISCARDED",
  "EXPIRED",
  "FAILED",
  "TIMED_OUT",
  "CANCELLED",
  "INTERRUPTED",
  "DECLINED",
  "LAPSED",
];

export interface ImageGenerationTarget {
  kind: ImageGenerationTargetKind;
  id: string;
  /** Actor: portrait | token. World: icon | header | background | map.
   * Lore: cover | lead | none. Scene: background | none. */
  role: string | null;
}

export interface GeneratedImageAsset {
  /** The job that made it. */
  id: string;
  assetKind: string;
  assetId: string;
  url: string;
  thumbnailUrl: string | null;
  attached: boolean;
  width: number;
  height: number;
}

/** Spec 129: a picture this one was painted from. Everything but the place
 * is null for whoever may not change what it shows. */
export interface UsedPictureReference {
  position: number;
  kind: "SHEET" | "VIEW" | "PORTRAIT" | null;
  version: number | null;
  /** The picture used is gone; a replaced one is not. */
  removed: boolean;
  name: string | null;
  id: string | null;
}

export interface ImageGenerationRecord {
  prompt: string;
  /** As it was asked. */
  negativePrompt: string;
  /** Spec 116: false when the model ignores it and it was not sent; null
   * when none was given or it is not known. */
  negativePromptUsed: boolean | null;
  workerName: string | null;
  modelLabel: string | null;
  seed: number | null;
  width: number;
  height: number;
  requestedByName: string;
  assistantClient: string | null;
  createdAt: string;
  /** Spec 125: who shared the generator that made it; null when it was the
   * asker's own. */
  sharedBy: string | null;
  /** Spec 129: what it was painted from, in order. */
  references: UsedPictureReference[];
}

/** Spec 125: how a request through a share stands with its sharer. */
export type SharedRequestApproval =
  "NOT_NEEDED" | "AWAITING" | "APPROVED" | "DECLINED" | "LAPSED" | "STOPPED";

/** Spec 125: a job asked through a share, as its asker sees it. */
export interface SharedRequestForAsker {
  approval: SharedRequestApproval;
  sharerName: string;
  declineReason: string | null;
}

/** Spec 125: how a generator stands for the caller now. */
export type SharedGeneratorState = "ONLINE" | "OFFLINE" | "PAUSED" | "AT_LIMIT";

/** Spec 125: a generator the caller may choose in the Generate dialog. */
export interface GeneratorChoice {
  /** Null: the caller's own generator. */
  shareId: string | null;
  /** "Your generator" or "{sharer}'s generator". */
  label: string;
  state: SharedGeneratorState;
  remainingToday: number | null;
  resetsAt: string | null;
  /** Spec 129: null for one's own when none is connected. */
  references: ReferenceSupport | null;
  /** Spec 129: where reference pictures go; null when it is one's own. */
  referencesNotice: string | null;
}

export interface ImageGenerationJob {
  id: string;
  worldId: string;
  target: ImageGenerationTarget;
  state: ImageGenerationState;
  stage: string | null;
  reasonCode: string | null;
  reasonMessage: string | null;
  shape: ImageShape;
  width: number;
  height: number;
  createdAt: string;
  finishedAt: string | null;
  candidateUrl: string | null;
  candidateExpiresAt: string | null;
  asset: GeneratedImageAsset | null;
  generation: ImageGenerationRecord;
  /** Spec 116: set when the "leave out" text is not used. */
  notice: string | null;
  /** Spec 125: null for a job on the asker's own generator. */
  sharedRequest: SharedRequestForAsker | null;
  /** Spec 129: it was painted from something players can't see, and they
   * would see it here: using it needs a yes. */
  hiddenReferences: boolean;
}

export interface ImageGenerationStatus {
  available: boolean;
  reason: string | null;
  message: string | null;
  modelLabel: string | null;
  /** Spec 116: null when no generator is connected. */
  negativePrompt: NegativePromptSupport | null;
  /** Spec 129: null when no generator is connected. */
  references: ReferenceSupport | null;
  /** How to steer a model that ignores "leave out" text; empty otherwise. */
  promptTips: string[];
  shapes: ImageShape[];
  remainingToday: number;
  inFlight: number;
  /** Spec 125: the caller's own generator (if connected) and every
   * generator shared with the world, each with its state for them. */
  generators: GeneratorChoice[];
}

export interface LocalAiKey {
  id: string;
  name: string;
  connected: boolean;
  lastSeenAt: string | null;
  reportedModelLabel: string | null;
  reportedVersion: string | null;
  /** Spec 116: null until it has said hello. */
  reportedNegativePrompt: NegativePromptSupport | null;
  /** Spec 129: null until it has said hello. */
  references: ReferenceSupport | null;
  createdAt: string;
  ownerName: string | null;
}

export interface GenerateImageInput {
  target: ImageGenerationTarget;
  /** May be empty for a reference sheet only (spec 131). */
  prompt: string;
  negativePrompt?: string | null;
  shape?: ImageShape | null;
  seed?: number | null;
  /** Spec 125: a generator shared with the world; null for one's own. */
  shareId?: string | null;
  /** Spec 129: what the character is, for a reference sheet only. */
  subject?: string | null;
  /** Spec 131: what the character is, for a reference sheet only. */
  depictedAs?: DepictedAs;
  /** Spec 131: the person's own words, with SOMETHING_ELSE. */
  depictedWords?: string | null;
  /** Spec 129: start a reference sheet from the current portrait. */
  fromPortrait?: boolean;
  /** Spec 129: what to paint from; none unless given. */
  references?: PictureReferenceInput[];
}

const ASSET = `id assetKind assetId url thumbnailUrl attached width height`;
const JOB = `
  id worldId
  target { kind id role }
  state stage reasonCode reasonMessage shape width height
  createdAt finishedAt candidateUrl candidateExpiresAt
  asset { ${ASSET} }
  notice
  sharedRequest { approval sharerName declineReason }
  generation {
    prompt negativePrompt negativePromptUsed workerName modelLabel seed width height
    requestedByName assistantClient createdAt sharedBy
    references { position kind version removed name id }
  }
  hiddenReferences
`;
const KEY = `id name connected lastSeenAt reportedModelLabel reportedVersion reportedNegativePrompt references createdAt ownerName`;

export async function fetchImageGenerationStatus(
  worldId: string,
): Promise<ImageGenerationStatus> {
  const data = await postGraphQL<{
    imageGenerationStatus: ImageGenerationStatus;
  }>(
    `query ImageGenerationStatus($worldId: UUID!) {
      imageGenerationStatus(worldId: $worldId) {
        available reason message modelLabel negativePrompt references promptTips shapes
        remainingToday inFlight
        generators { shareId label state remainingToday resetsAt references referencesNotice }
      }
    }`,
    { worldId },
  );
  return data.imageGenerationStatus;
}

export async function generateImage(
  input: GenerateImageInput,
): Promise<ImageGenerationJob> {
  const data = await postGraphQL<{ generateImage: ImageGenerationJob }>(
    `mutation GenerateImage($input: GenerateImageInput!) {
      generateImage(input: $input) { ${JOB} }
    }`,
    { input },
  );
  return data.generateImage;
}

/** The job, after waiting up to `waitSeconds` (0-25) for it to change. */
export async function fetchImageGenerationJob(
  id: string,
  waitSeconds = 0,
): Promise<ImageGenerationJob> {
  const data = await postGraphQL<{ imageGenerationJob: ImageGenerationJob }>(
    `query ImageGenerationJob($id: UUID!, $waitSeconds: Int!) {
      imageGenerationJob(id: $id, waitSeconds: $waitSeconds) { ${JOB} }
    }`,
    { id, waitSeconds },
    { timeoutMs: (waitSeconds + 15) * 1000 },
  );
  return data.imageGenerationJob;
}

export async function fetchMyImageGenerationJobs(
  worldId: string,
): Promise<ImageGenerationJob[]> {
  const data = await postGraphQL<{
    myImageGenerationJobs: ImageGenerationJob[];
  }>(
    `query MyImageGenerationJobs($worldId: UUID!) {
      myImageGenerationJobs(worldId: $worldId) { ${JOB} }
    }`,
    { worldId },
  );
  return data.myImageGenerationJobs;
}

export async function cancelImageGeneration(
  jobId: string,
): Promise<ImageGenerationJob> {
  const data = await postGraphQL<{
    cancelImageGeneration: ImageGenerationJob;
  }>(
    `mutation CancelImageGeneration($jobId: UUID!) {
      cancelImageGeneration(jobId: $jobId) { ${JOB} }
    }`,
    { jobId },
  );
  return data.cancelImageGeneration;
}

export async function acceptGeneratedImage(
  jobId: string,
  confirmHidden: boolean,
): Promise<GeneratedImageAsset> {
  const data = await postGraphQL<{
    acceptGeneratedImage: GeneratedImageAsset;
  }>(
    `mutation AcceptGeneratedImage($jobId: UUID!, $confirmHidden: Boolean!) {
      acceptGeneratedImage(jobId: $jobId, confirmHidden: $confirmHidden) { ${ASSET} }
    }`,
    { jobId, confirmHidden },
  );
  return data.acceptGeneratedImage;
}

export async function discardGeneratedImage(
  jobId: string,
): Promise<ImageGenerationJob> {
  const data = await postGraphQL<{
    discardGeneratedImage: ImageGenerationJob;
  }>(
    `mutation DiscardGeneratedImage($jobId: UUID!) {
      discardGeneratedImage(jobId: $jobId) { ${JOB} }
    }`,
    { jobId },
  );
  return data.discardGeneratedImage;
}

export async function fetchMyLocalAiKeys(): Promise<LocalAiKey[]> {
  const data = await postGraphQL<{ myLocalAiKeys: LocalAiKey[] }>(
    `query MyLocalAiKeys { myLocalAiKeys { ${KEY} } }`,
  );
  return data.myLocalAiKeys;
}

export async function createLocalAiKey(
  name: string,
): Promise<{ key: LocalAiKey; secret: string }> {
  const data = await postGraphQL<{
    createLocalAiKey: { key: LocalAiKey; secret: string };
  }>(
    `mutation CreateLocalAiKey($name: String!) {
      createLocalAiKey(name: $name) { secret key { ${KEY} } }
    }`,
    { name },
  );
  return data.createLocalAiKey;
}

export async function revokeLocalAiKey(id: string): Promise<boolean> {
  const data = await postGraphQL<{ revokeLocalAiKey: boolean }>(
    `mutation RevokeLocalAiKey($id: UUID!) { revokeLocalAiKey(id: $id) }`,
    { id },
  );
  return data.revokeLocalAiKey;
}

/** How many pictures one world asked for on one day, by outcome. */
export interface ImageGenerationCount {
  worldId: string;
  worldName: string;
  /** YYYY-MM-DD, UTC. */
  day: string;
  outcome: ImageGenerationState;
  count: number;
}

/** Spec 124 US5: an open report about a generated picture. No prompt. */
export interface PictureReport {
  id: string;
  pictureId: string;
  worldId: string;
  worldName: string | null;
  targetKind: ImageGenerationTargetKind | null;
  imageUrl: string | null;
  openedAt: string;
  reasons: { reason: string; at: string }[];
  promptViews: number;
}

/** Administrators: counts, open reports, and every connected suite. */
export async function fetchImageGenerationsAdmin(): Promise<{
  counts: ImageGenerationCount[];
  reports: PictureReport[];
  suites: LocalAiKey[];
}> {
  const data = await postGraphQL<{
    imageGenerations: ImageGenerationCount[];
    pictureReports: PictureReport[];
    connectedLocalAiSuites: LocalAiKey[];
  }>(
    `query ImageGenerationsAdmin {
      imageGenerations(days: 30) { worldId worldName day outcome count }
      pictureReports {
        id pictureId worldId worldName targetKind imageUrl openedAt
        reasons { reason at }
        promptViews
      }
      connectedLocalAiSuites { ${KEY} }
    }`,
  );
  return {
    counts: data.imageGenerations,
    reports: data.pictureReports,
    suites: data.connectedLocalAiSuites,
  };
}

/**
 * Administrators: a reported picture's record, from its open report. The
 * opening is recorded on the report and the person who asked is told.
 */
export async function openReportedRecord(
  reportId: string,
): Promise<ImageGenerationRecord> {
  const data = await postGraphQL<{
    imageGenerationRecord: ImageGenerationRecord;
  }>(
    `query ImageGenerationRecord($reportId: UUID!) {
      imageGenerationRecord(reportId: $reportId) {
        prompt negativePrompt negativePromptUsed workerName modelLabel seed width height
        requestedByName assistantClient createdAt sharedBy
      }
    }`,
    { reportId },
  );
  return data.imageGenerationRecord;
}

/** Administrators: close a picture report. Whether it was open. */
export async function closePictureReport(reportId: string): Promise<boolean> {
  const data = await postGraphQL<{ closePictureReport: boolean }>(
    `mutation ClosePictureReport($reportId: UUID!) {
      closePictureReport(reportId: $reportId)
    }`,
    { reportId },
  );
  return data.closePictureReport;
}
