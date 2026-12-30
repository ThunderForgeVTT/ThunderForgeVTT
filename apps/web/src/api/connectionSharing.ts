import { postGraphQL } from "@/api/graphqlClient";
import type {
  ImageGenerationState,
  ImageGenerationTargetKind,
  SharedGeneratorState,
  SharedRequestApproval,
} from "@/api/imageGeneration";

/**
 * Spec 125: sharing a connection (by this spec, an image generator) with a
 * world. The only file of this feature that talks to GraphQL for shares;
 * the Generate dialog's choice of generator comes with
 * `imageGenerationStatus.generators` (`@/api/imageGeneration`).
 */

export type ShareableKind = "LOCAL_AI";
export type ShareRunMode = "AT_ONCE" | "WAITS_FOR_APPROVAL";
export type ShareTargets = "OWN_CHARACTERS" | "WHAT_THEY_MAY_CHANGE";
export type ShareEndReason =
  | "STOPPED"
  | "STOPPED_BY_GM"
  | "SHARING_TURNED_OFF"
  | "CONNECTION_REVOKED"
  | "SHARER_LEFT";

export interface ConnectionShareRules {
  runMode: ShareRunMode;
  /** Per member per rolling day; null: no cap. */
  dailyCap: number | null;
  targets: ShareTargets;
  sharerFirst: boolean;
}

/** The defaults a new share starts with (research D11). */
export const DEFAULT_SHARE_RULES: ConnectionShareRules = {
  runMode: "AT_ONCE",
  dailyCap: null,
  targets: "OWN_CHARACTERS",
  sharerFirst: true,
};

export interface WorldSummary {
  id: string;
  name: string;
}

/** A request through a share, as its sharer sees it: no prompt, no picture. */
export interface SharedRequestSummary {
  id: string;
  askerName: string;
  targetKind: ImageGenerationTargetKind;
  state: ImageGenerationState;
  approval: SharedRequestApproval;
  createdAt: string;
}

/** A share, as its sharer sees it. */
export interface ConnectionShare {
  id: string;
  kind: ShareableKind;
  connectionId: string;
  connectionName: string;
  world: WorldSummary;
  rules: ConnectionShareRules;
  paused: boolean;
  createdAt: string;
  endedAt: string | null;
  endedReason: ShareEndReason | null;
  recentRequests: SharedRequestSummary[];
}

/** A share, as a member of its world sees it. */
export interface WorldConnectionShare {
  id: string;
  kind: ShareableKind;
  sharerName: string;
  modelLabel: string | null;
  rules: ConnectionShareRules;
  state: SharedGeneratorState;
  remainingToday: number | null;
  resetsAt: string | null;
  mine: boolean;
}

export interface WorldConnectionSharing {
  /** Whether members may share with the world. */
  allowed: boolean;
  shares: WorldConnectionShare[];
}

export interface ShareConnectionInput {
  kind: ShareableKind;
  connectionId: string;
  worldId: string;
  rules: ConnectionShareRules;
}

const RULES = `rules { runMode dailyCap targets sharerFirst }`;
const SHARE = `
  id kind connectionId connectionName
  world { id name }
  ${RULES}
  paused createdAt endedAt endedReason
  recentRequests { id askerName targetKind state approval createdAt }
`;

export async function shareConnection(
  input: ShareConnectionInput,
): Promise<ConnectionShare> {
  const data = await postGraphQL<{ shareConnection: ConnectionShare }>(
    `mutation ShareConnection($input: ShareConnectionInput!) {
      shareConnection(input: $input) { ${SHARE} }
    }`,
    { input },
  );
  return data.shareConnection;
}

export async function fetchMyConnectionShares(
  includeEnded = false,
): Promise<ConnectionShare[]> {
  const data = await postGraphQL<{ myConnectionShares: ConnectionShare[] }>(
    `query MyConnectionShares($includeEnded: Boolean!) {
      myConnectionShares(includeEnded: $includeEnded) { ${SHARE} }
    }`,
    { includeEnded },
  );
  return data.myConnectionShares;
}

export async function fetchWorldConnectionShares(
  worldId: string,
): Promise<WorldConnectionSharing> {
  const data = await postGraphQL<{
    worldConnectionShares: WorldConnectionSharing;
  }>(
    `query WorldConnectionShares($worldId: UUID!) {
      worldConnectionShares(worldId: $worldId) {
        allowed
        shares {
          id kind sharerName modelLabel ${RULES}
          state remainingToday resetsAt mine
        }
      }
    }`,
    { worldId },
  );
  return data.worldConnectionShares;
}

/** A world a person belongs to, and whether its Game Master lets members
 * share generators with it (FR-030). */
export interface ShareableWorld extends WorldSummary {
  sharingAllowed: boolean;
}

/** The worlds a person may share with: every world they belong to, by name,
 * each saying whether sharing is allowed there. */
export async function fetchShareableWorlds(): Promise<ShareableWorld[]> {
  const data = await postGraphQL<{
    myWorldsWithRole: { world: WorldSummary }[];
  }>(
    `query ShareableWorlds {
      myWorldsWithRole { world { id name } }
    }`,
  );
  const worlds = data.myWorldsWithRole.map((entry) => entry.world);
  return Promise.all(
    worlds.map(async (world) => {
      try {
        const sharing = await fetchWorldConnectionShares(world.id);
        return { ...world, sharingAllowed: sharing.allowed };
      } catch {
        return { ...world, sharingAllowed: false };
      }
    }),
  );
}

/** Spec 125 US2: a request waiting for the sharer's decision. The only
 * place the sharer sees an asker's description (FR-050). */
export interface PendingSharedRequest {
  id: string;
  world: WorldSummary;
  askerName: string;
  target: { kind: ImageGenerationTargetKind; id: string; role: string | null };
  targetLabel: string;
  prompt: string;
  negativePrompt: string;
  /** Spec 129: how many reference pictures come with it. The sharer is told
   * nothing else about them. */
  referenceCount: number;
  createdAt: string;
  lapsesAt: string;
}

const SUMMARY = `id askerName targetKind state approval createdAt`;

export async function updateConnectionShare(
  shareId: string,
  change: { rules?: ConnectionShareRules; paused?: boolean },
): Promise<ConnectionShare> {
  const data = await postGraphQL<{ updateConnectionShare: ConnectionShare }>(
    `mutation UpdateConnectionShare($shareId: UUID!, $rules: ConnectionShareRulesInput, $paused: Boolean) {
      updateConnectionShare(shareId: $shareId, rules: $rules, paused: $paused) { ${SHARE} }
    }`,
    { shareId, rules: change.rules ?? null, paused: change.paused ?? null },
  );
  return data.updateConnectionShare;
}

export async function stopConnectionShare(shareId: string): Promise<boolean> {
  const data = await postGraphQL<{ stopConnectionShare: boolean }>(
    `mutation StopConnectionShare($shareId: UUID!) {
      stopConnectionShare(shareId: $shareId)
    }`,
    { shareId },
  );
  return data.stopConnectionShare;
}

/** A Game Master stops a member's share with their world. */
export async function stopWorldConnectionShare(
  shareId: string,
): Promise<boolean> {
  const data = await postGraphQL<{ stopWorldConnectionShare: boolean }>(
    `mutation StopWorldConnectionShare($shareId: UUID!) {
      stopWorldConnectionShare(shareId: $shareId)
    }`,
    { shareId },
  );
  return data.stopWorldConnectionShare;
}

/** A Game Master decides whether members share generators with the world. */
export async function setWorldConnectionSharing(
  worldId: string,
  allowed: boolean,
): Promise<boolean> {
  const data = await postGraphQL<{
    setWorldConnectionSharing: { allowed: boolean };
  }>(
    `mutation SetWorldConnectionSharing($worldId: UUID!, $allowed: Boolean!) {
      setWorldConnectionSharing(worldId: $worldId, allowed: $allowed) { allowed }
    }`,
    { worldId, allowed },
  );
  return data.setWorldConnectionSharing.allowed;
}

export async function fetchPendingSharedRequests(): Promise<
  PendingSharedRequest[]
> {
  const data = await postGraphQL<{
    pendingSharedRequests: PendingSharedRequest[];
  }>(
    `query PendingSharedRequests {
      pendingSharedRequests {
        id world { id name } askerName target { kind id role } targetLabel
        prompt negativePrompt referenceCount createdAt lapsesAt
      }
    }`,
  );
  return data.pendingSharedRequests;
}

export async function approveSharedRequest(
  sharedRequestId: string,
): Promise<SharedRequestSummary> {
  const data = await postGraphQL<{
    approveSharedRequest: SharedRequestSummary;
  }>(
    `mutation ApproveSharedRequest($sharedRequestId: UUID!) {
      approveSharedRequest(sharedRequestId: $sharedRequestId) { ${SUMMARY} }
    }`,
    { sharedRequestId },
  );
  return data.approveSharedRequest;
}

export async function declineSharedRequest(
  sharedRequestId: string,
  reason: string | null,
): Promise<SharedRequestSummary> {
  const data = await postGraphQL<{
    declineSharedRequest: SharedRequestSummary;
  }>(
    `mutation DeclineSharedRequest($sharedRequestId: UUID!, $reason: String) {
      declineSharedRequest(sharedRequestId: $sharedRequestId, reason: $reason) { ${SUMMARY} }
    }`,
    { sharedRequestId, reason },
  );
  return data.declineSharedRequest;
}
