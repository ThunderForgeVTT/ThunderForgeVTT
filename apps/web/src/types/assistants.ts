/** Spec 107 US3: the shapes `api/assistants.ts` reads and writes. */

export type AssistantPerspective = "GAME_MASTER" | "CHARACTER";

export interface AssistantScope {
  id: string;
  explanation: string;
}

export interface ActorSummary {
  id: string;
  label: string;
}

export interface AssistantWorldChoice {
  worldId: string;
  name: string;
  gameMasterOffered: boolean;
  characters: ActorSummary[];
  /** False where this world's Game Master has not allowed writing. */
  writingAllowed: boolean;
}

export interface AssistantConsentRequest {
  id: string;
  clientName: string;
  redirectHost: string;
  requestedScopes: AssistantScope[];
  worlds: AssistantWorldChoice[];
  expiresAt: string;
}

export interface AssistantWorldGrant {
  worldId: string;
  perspective: AssistantPerspective;
  actorId?: string | null;
}

export interface AssistantConnectionWorld {
  worldId: string;
  name: string;
  perspective: AssistantPerspective;
  character: ActorSummary | null;
}

export interface AssistantCall {
  tool: string;
  outcome: string;
  at: string;
}

export interface AssistantCallPage {
  calls: AssistantCall[];
  nextCursor: string | null;
}

export interface AssistantUsage {
  contentWrites: number;
  bytesWritten: number;
  thisMonthBytes: number;
}

export interface AssistantConnection {
  id: string;
  clientName: string;
  scopes: AssistantScope[];
  worlds: AssistantConnectionWorld[];
  createdAt: string;
  lastUsedAt: string;
  recentCalls: AssistantCallPage;
  usage: AssistantUsage;
}

export interface WorldAssistantCapabilities {
  playersConnect: boolean;
  playersWrite: boolean;
  gameMastersConnect: boolean;
  gmCharacterWrite: boolean;
  updatedBy: { id: string; username: string; displayName: string } | null;
  updatedAt: string | null;
}

export type WorldAssistantCapabilitiesInput = Pick<
  WorldAssistantCapabilities,
  "playersConnect" | "playersWrite" | "gameMastersConnect" | "gmCharacterWrite"
>;
