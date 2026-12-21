import { postGraphQL } from "@/api/graphqlClient";

/**
 * Spec 123 (research D7): a world's sessions, started and ended by its Game
 * Master. Each start and end is a world event; a registered world's Discord
 * channel hears of them when it chose sessions.
 */
export interface WorldSession {
  worldId: string;
  inProgress: boolean;
  /** When the session under way started; `null` when none is. */
  since: string | null;
}

const FIELDS = "worldId inProgress since";

export function getWorldSession(worldId: string): Promise<WorldSession> {
  return postGraphQL<{ worldSession: WorldSession }>(
    `query WorldSession($worldId: UUID!) { worldSession(worldId: $worldId) { ${FIELDS} } }`,
    { worldId },
  ).then((data) => data.worldSession);
}

export function startWorldSession(worldId: string): Promise<WorldSession> {
  return postGraphQL<{ startWorldSession: WorldSession }>(
    `mutation StartWorldSession($worldId: UUID!) { startWorldSession(worldId: $worldId) { ${FIELDS} } }`,
    { worldId },
  ).then((data) => data.startWorldSession);
}

export function endWorldSession(worldId: string): Promise<WorldSession> {
  return postGraphQL<{ endWorldSession: WorldSession }>(
    `mutation EndWorldSession($worldId: UUID!) { endWorldSession(worldId: $worldId) { ${FIELDS} } }`,
    { worldId },
  ).then((data) => data.endWorldSession);
}
