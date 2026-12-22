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

/** The worlds a person may share with: every world they belong to, by name. */
export async function fetchShareableWorlds(): Promise<WorldSummary[]> {
  const data = await postGraphQL<{
    myWorldsWithRole: { world: WorldSummary }[];
  }>(
    `query ShareableWorlds {
      myWorldsWithRole { world { id name } }
    }`,
  );
  return data.myWorldsWithRole.map((entry) => entry.world);
}
