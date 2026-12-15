import { postGraphQL } from "@/api/graphqlClient";
import type {
  AssistantCallPage,
  AssistantConnection,
  AssistantConsentRequest,
  AssistantWorldGrant,
  WorldAssistantCapabilities,
  WorldAssistantCapabilitiesInput,
} from "@/types/assistants";

/**
 * Spec 107 US3: connecting an assistant, the person's connections, and a
 * world's assistant capabilities. None of these is reachable by an
 * assistant itself; they are the person's and the Game Master's decisions.
 */

export async function getConsentRequest(
  id: string,
): Promise<AssistantConsentRequest | null> {
  const data = await postGraphQL<{
    assistantConsentRequest: AssistantConsentRequest | null;
  }>(
    `query AssistantConsentRequest($id: UUID!) {
      assistantConsentRequest(id: $id) {
        id clientName redirectHost expiresAt
        requestedScopes { id explanation }
        worlds { worldId name gameMasterOffered writingAllowed characters { id label } }
      }
    }`,
    { id },
  );
  return data.assistantConsentRequest;
}

/** Approves; the URL to send the browser to. */
export async function approveConsent(
  id: string,
  worlds: AssistantWorldGrant[],
  scopes: string[],
): Promise<string> {
  const data = await postGraphQL<{ approveAssistantConsent: string }>(
    `mutation ApproveAssistantConsent($id: UUID!, $worlds: [AssistantWorldGrantInput!]!, $scopes: [String!]!) {
      approveAssistantConsent(id: $id, worlds: $worlds, scopes: $scopes)
    }`,
    { id, worlds, scopes },
  );
  return data.approveAssistantConsent;
}

/** Declines; the URL to send the browser to. */
export async function declineConsent(id: string): Promise<string> {
  const data = await postGraphQL<{ declineAssistantConsent: string }>(
    `mutation DeclineAssistantConsent($id: UUID!) { declineAssistantConsent(id: $id) }`,
    { id },
  );
  return data.declineAssistantConsent;
}

const CALL_FIELDS = `calls { tool outcome at } nextCursor`;

export async function getMyAssistantConnections(): Promise<
  AssistantConnection[]
> {
  const data = await postGraphQL<{
    myAssistantConnections: AssistantConnection[];
  }>(
    `query MyAssistantConnections {
      myAssistantConnections {
        id clientName createdAt lastUsedAt
        scopes { id explanation }
        worlds { worldId name perspective character { id label } }
        recentCalls(first: 10) { ${CALL_FIELDS} }
        usage { contentWrites bytesWritten thisMonthBytes }
      }
    }`,
  );
  return data.myAssistantConnections;
}

/** The next page of one connection's calls. */
export async function getMoreCalls(
  connectionId: string,
  after: string,
): Promise<AssistantCallPage> {
  const data = await postGraphQL<{
    myAssistantConnections: { id: string; recentCalls: AssistantCallPage }[];
  }>(
    `query MoreAssistantCalls($after: String) {
      myAssistantConnections { id recentCalls(first: 10, after: $after) { ${CALL_FIELDS} } }
    }`,
    { after },
  );
  const found = data.myAssistantConnections.find((c) => c.id === connectionId);
  return found?.recentCalls ?? { calls: [], nextCursor: null };
}

export async function revokeAssistantConnection(id: string): Promise<boolean> {
  const data = await postGraphQL<{ revokeAssistantConnection: boolean }>(
    `mutation RevokeAssistantConnection($id: UUID!) { revokeAssistantConnection(id: $id) }`,
    { id },
  );
  return data.revokeAssistantConnection;
}

const CAPABILITY_FIELDS = `
  playersConnect playersWrite gameMastersConnect gmCharacterWrite
  updatedBy { id username displayName } updatedAt
`;

export async function getWorldAssistantCapabilities(
  worldId: string,
): Promise<WorldAssistantCapabilities> {
  const data = await postGraphQL<{
    world: { assistantCapabilities: WorldAssistantCapabilities };
  }>(
    `query WorldAssistantCapabilities($worldId: UUID!) {
      world(id: $worldId) { assistantCapabilities { ${CAPABILITY_FIELDS} } }
    }`,
    { worldId },
  );
  return data.world.assistantCapabilities;
}

export async function setWorldAssistantCapabilities(
  worldId: string,
  input: WorldAssistantCapabilitiesInput,
): Promise<WorldAssistantCapabilities> {
  const data = await postGraphQL<{
    setWorldAssistantCapabilities: WorldAssistantCapabilities;
  }>(
    `mutation SetWorldAssistantCapabilities($worldId: UUID!, $input: WorldAssistantCapabilitiesInput!) {
      setWorldAssistantCapabilities(worldId: $worldId, input: $input) { ${CAPABILITY_FIELDS} }
    }`,
    { worldId, input },
  );
  return data.setWorldAssistantCapabilities;
}

/** Spec 107 T083 (SC-010): one account's assistant writing in one month. */
export interface AssistantAccountUsage {
  user: { id: string; username: string; displayName: string };
  month: string;
  contentWrites: number;
  bytesWritten: number;
}

/** Administrators only: what assistants wrote, per account and month. */
export async function getAssistantUsageByAccount(
  months = 3,
): Promise<AssistantAccountUsage[]> {
  const data = await postGraphQL<{
    assistantUsageByAccount: AssistantAccountUsage[];
  }>(
    `query AssistantUsageByAccount($months: Int!) {
      assistantUsageByAccount(months: $months) {
        user { id username displayName } month contentWrites bytesWritten
      }
    }`,
    { months },
  );
  return data.assistantUsageByAccount;
}
