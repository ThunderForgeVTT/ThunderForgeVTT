import { postGraphQL } from "@/api/graphqlClient";

/** Spec 116: what a model does with "leave out" text. */
export type NegativePromptSupport = "HONOURED" | "IGNORED" | "UNKNOWN";

/**
 * Spec 112: pictures made on a person's own local AI suite, and the keys
 * that connect it. The only file of this feature that talks to GraphQL;
 * components use `useImageGeneration` and `useLocalAiKeys`.
 */

export type ImageGenerationTargetKind =
  | "LORE_ENTRY"
  | "ACTOR"
  | "WORLD"
  | "SCENE";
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
  | "INTERRUPTED";

export const FINAL_STATES: readonly ImageGenerationState[] = [
  "ACCEPTED",
  "DISCARDED",
  "EXPIRED",
  "FAILED",
  "TIMED_OUT",
  "CANCELLED",
  "INTERRUPTED",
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
}

export interface ImageGenerationStatus {
  available: boolean;
  reason: string | null;
  message: string | null;
  modelLabel: string | null;
  /** Spec 116: null when no generator is connected. */
  negativePrompt: NegativePromptSupport | null;
  /** How to steer a model that ignores "leave out" text; empty otherwise. */
  promptTips: string[];
  shapes: ImageShape[];
  remainingToday: number;
  inFlight: number;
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
  createdAt: string;
  ownerName: string | null;
}

export interface GenerateImageInput {
  target: ImageGenerationTarget;
  prompt: string;
  negativePrompt?: string | null;
  shape?: ImageShape | null;
  seed?: number | null;
}

const ASSET = `id assetKind assetId url thumbnailUrl attached width height`;
const JOB = `
  id worldId
  target { kind id role }
  state stage reasonCode reasonMessage shape width height
  createdAt finishedAt candidateUrl candidateExpiresAt
  asset { ${ASSET} }
  notice
  generation {
    prompt negativePrompt negativePromptUsed workerName modelLabel seed width height
    requestedByName assistantClient createdAt
  }
`;
const KEY = `id name connected lastSeenAt reportedModelLabel reportedVersion reportedNegativePrompt createdAt ownerName`;

export async function fetchImageGenerationStatus(
  worldId: string,
): Promise<ImageGenerationStatus> {
  const data = await postGraphQL<{
    imageGenerationStatus: ImageGenerationStatus;
  }>(
    `query ImageGenerationStatus($worldId: UUID!) {
      imageGenerationStatus(worldId: $worldId) {
        available reason message modelLabel negativePrompt promptTips shapes
        remainingToday inFlight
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
): Promise<GeneratedImageAsset> {
  const data = await postGraphQL<{
    acceptGeneratedImage: GeneratedImageAsset;
  }>(
    `mutation AcceptGeneratedImage($jobId: UUID!) {
      acceptGeneratedImage(jobId: $jobId) { ${ASSET} }
    }`,
    { jobId },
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

export interface ImageGenerationSummary {
  id: string;
  worldId: string;
  worldName: string;
  requestedByName: string;
  targetKind: ImageGenerationTargetKind;
  state: ImageGenerationState;
  workerName: string | null;
  assistantClient: string | null;
  createdAt: string;
}

/** Administrators: recent generations, and every connected suite. */
export async function fetchImageGenerationsAdmin(): Promise<{
  generations: ImageGenerationSummary[];
  suites: LocalAiKey[];
}> {
  const data = await postGraphQL<{
    imageGenerations: ImageGenerationSummary[];
    connectedLocalAiSuites: LocalAiKey[];
  }>(
    `query ImageGenerationsAdmin {
      imageGenerations(first: 100) {
        id worldId worldName requestedByName targetKind state workerName
        assistantClient createdAt
      }
      connectedLocalAiSuites { ${KEY} }
    }`,
  );
  return {
    generations: data.imageGenerations,
    suites: data.connectedLocalAiSuites,
  };
}

/** Administrators: one generation's full record, for answering a notice. */
export async function fetchImageGenerationRecord(
  id: string,
): Promise<ImageGenerationRecord | null> {
  const data = await postGraphQL<{
    imageGenerationRecord: ImageGenerationRecord | null;
  }>(
    `query ImageGenerationRecord($id: UUID!) {
      imageGenerationRecord(id: $id) {
        prompt negativePrompt negativePromptUsed workerName modelLabel seed width height
        requestedByName assistantClient createdAt
      }
    }`,
    { id },
  );
  return data.imageGenerationRecord;
}
