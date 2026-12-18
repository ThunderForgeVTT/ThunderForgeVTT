/**
 * Spec 118: the D&D Beyond connection and the import jobs.
 *
 * The connection is the signed-in person's own (a username and, optionally, a
 * sign-in session that is write-only: only its metadata ever comes back).
 * An import is a job on the server; its state reaches the page through
 * `subscribeToDndBeyondImportJob`, with `fetchDndBeyondImportJob` as the
 * fallback.
 */

import { postGraphQL } from "@/api/graphqlClient";
import type { SheetCorrections } from "@/api/sheetImport";

export interface DndBeyondSessionStatus {
  savedAt: string;
  lastUsedAt: string | null;
  refusedAt: string | null;
  /** At most the last four characters, the rest masked. */
  hint: string;
}

export interface DndBeyondConnection {
  username: string | null;
  session: DndBeyondSessionStatus | null;
  /** Whether this server can store a sign-in at all (a master key is set). */
  canStoreSession: boolean;
}

export type DndBeyondImportState =
  | "QUEUED"
  | "DOWNLOADING"
  | "PARSING"
  | "READY_FOR_REVIEW"
  | "IMPORTING"
  | "DONE"
  | "FAILED"
  | "CANCELLED"
  | "EXPIRED";

export const ENDED_STATES: readonly DndBeyondImportState[] = [
  "DONE",
  "FAILED",
  "CANCELLED",
  "EXPIRED",
];

export interface DndBeyondImportJob {
  id: string;
  worldId: string;
  actorId: string | null;
  link: string;
  state: DndBeyondImportState;
  reasonCode: string | null;
  reasonMessage: string | null;
  usedSession: boolean;
  importId: string | null;
  assistantClient: string | null;
  createdAt: string;
  stateAt: string;
  reviewExpiresAt: string | null;
}

export interface DndBeyondImportReview {
  jobId: string;
  actorId: string;
  reading: unknown;
  planHash: string;
}

const CONNECTION = `username canStoreSession session { savedAt lastUsedAt refusedAt hint }`;
export const JOB_FIELDS = `id worldId actorId link state reasonCode reasonMessage usedSession importId assistantClient createdAt stateAt reviewExpiresAt`;

export async function fetchDndBeyondConnection(): Promise<DndBeyondConnection> {
  const data = await postGraphQL<{
    myDndBeyondConnection: DndBeyondConnection;
  }>(`query MyDndBeyondConnection { myDndBeyondConnection { ${CONNECTION} } }`);
  return data.myDndBeyondConnection;
}

export async function setDndBeyondUsername(
  username: string,
): Promise<DndBeyondConnection> {
  const data = await postGraphQL<{ setDndBeyondUsername: DndBeyondConnection }>(
    `mutation SetDndBeyondUsername($username: String!) {
      setDndBeyondUsername(username: $username) { ${CONNECTION} }
    }`,
    { username },
  );
  return data.setDndBeyondUsername;
}

export async function removeDndBeyondConnection(): Promise<DndBeyondConnection> {
  const data = await postGraphQL<{
    removeDndBeyondConnection: DndBeyondConnection;
  }>(
    `mutation RemoveDndBeyondConnection { removeDndBeyondConnection { ${CONNECTION} } }`,
  );
  return data.removeDndBeyondConnection;
}

/** Save the sign-in. The value is never returned, by this or anything else. */
export async function setDndBeyondSession(
  value: string,
): Promise<DndBeyondConnection> {
  const data = await postGraphQL<{ setDndBeyondSession: DndBeyondConnection }>(
    `mutation SetDndBeyondSession($value: String!) {
      setDndBeyondSession(value: $value) { ${CONNECTION} }
    }`,
    { value },
  );
  return data.setDndBeyondSession;
}

export async function removeDndBeyondSession(): Promise<DndBeyondConnection> {
  const data = await postGraphQL<{
    removeDndBeyondSession: DndBeyondConnection;
  }>(
    `mutation RemoveDndBeyondSession { removeDndBeyondSession { ${CONNECTION} } }`,
  );
  return data.removeDndBeyondSession;
}

/** Start an import onto an actor; with no link, the actor's own (a resync). */
export async function startDndBeyondImport(
  actorId: string,
  link: string | null,
): Promise<DndBeyondImportJob> {
  const data = await postGraphQL<{ startDndBeyondImport: DndBeyondImportJob }>(
    `mutation StartDndBeyondImport($input: StartDndBeyondImportInput!) {
      startDndBeyondImport(input: $input) { ${JOB_FIELDS} }
    }`,
    { input: { actorId, link } },
  );
  return data.startDndBeyondImport;
}

export async function fetchDndBeyondImportJob(
  jobId: string,
): Promise<DndBeyondImportJob> {
  const data = await postGraphQL<{ dndBeyondImportJob: DndBeyondImportJob }>(
    `query DndBeyondImportJob($jobId: UUID!) {
      dndBeyondImportJob(jobId: $jobId) { ${JOB_FIELDS} }
    }`,
    { jobId },
  );
  return data.dndBeyondImportJob;
}

export async function fetchActorDndBeyondImportJobs(
  actorId: string,
): Promise<DndBeyondImportJob[]> {
  const data = await postGraphQL<{
    actorDndBeyondImportJobs: DndBeyondImportJob[];
  }>(
    `query ActorDndBeyondImportJobs($actorId: UUID!) {
      actorDndBeyondImportJobs(actorId: $actorId) { ${JOB_FIELDS} }
    }`,
    { actorId },
  );
  return data.actorDndBeyondImportJobs;
}

export async function fetchDndBeyondImportReview(
  jobId: string,
): Promise<DndBeyondImportReview> {
  const data = await postGraphQL<{
    dndBeyondImportReview: DndBeyondImportReview;
  }>(
    `query DndBeyondImportReview($jobId: UUID!) {
      dndBeyondImportReview(jobId: $jobId) { jobId actorId reading planHash }
    }`,
    { jobId },
  );
  return data.dndBeyondImportReview;
}

export interface AcceptDndBeyondImport {
  jobId: string;
  planHash: string;
  corrections: SheetCorrections;
  overwritePlayState: string[];
  clearDescription: boolean;
}

export async function acceptDndBeyondImport(
  input: AcceptDndBeyondImport,
): Promise<DndBeyondImportJob> {
  const data = await postGraphQL<{ acceptDndBeyondImport: DndBeyondImportJob }>(
    `mutation AcceptDndBeyondImport($input: AcceptDndBeyondImportInput!) {
      acceptDndBeyondImport(input: $input) { ${JOB_FIELDS} }
    }`,
    { input },
  );
  return data.acceptDndBeyondImport;
}

export async function cancelDndBeyondImport(
  jobId: string,
): Promise<DndBeyondImportJob> {
  const data = await postGraphQL<{ cancelDndBeyondImport: DndBeyondImportJob }>(
    `mutation CancelDndBeyondImport($jobId: UUID!) {
      cancelDndBeyondImport(jobId: $jobId) { ${JOB_FIELDS} }
    }`,
    { jobId },
  );
  return data.cancelDndBeyondImport;
}

/** Set or clear (null) the actor's D&D Beyond link. Returns the stored link. */
export async function setActorDndBeyondLink(
  actorId: string,
  link: string | null,
): Promise<string | null> {
  const data = await postGraphQL<{ setActorDndBeyondLink: string | null }>(
    `mutation SetActorDndBeyondLink($actorId: UUID!, $link: String) {
      setActorDndBeyondLink(actorId: $actorId, link: $link)
    }`,
    { actorId, link },
  );
  return data.setActorDndBeyondLink;
}

/** The actor's D&D Beyond link, for those who may import onto it. */
export async function fetchActorDndBeyondLink(
  actorId: string,
): Promise<string | null> {
  const data = await postGraphQL<{ actorDndBeyondLink: string | null }>(
    `query ActorDndBeyondLink($actorId: UUID!) {
      actorDndBeyondLink(actorId: $actorId)
    }`,
    { actorId },
  );
  return data.actorDndBeyondLink;
}
