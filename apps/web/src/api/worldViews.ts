import { postGraphQL } from "@/api/graphqlClient";
import { WORLD_ACTOR_FIELDS } from "@/api/actors";
import type { WorldActorRecord } from "@/types/actor";

/**
 * Spec 105 US3 (FR-016, FR-018): the player's own characters, and the
 * recap the Game Master writes for players.
 */

/** The characters the reader holds here, the claimed one first. */
export async function getMyCharacters(
  worldId: string,
): Promise<WorldActorRecord[]> {
  const data = await postGraphQL<{ myCharacters: WorldActorRecord[] }>(
    `
      query MyCharacters($worldId: UUID!) {
        myCharacters(worldId: $worldId) {
          ${WORLD_ACTOR_FIELDS}
        }
      }
    `,
    { worldId },
  );
  return data.myCharacters;
}

export interface PlayersRecap {
  playersRecap: string | null;
  playersRecapHtml: string | null;
  playersRecapUpdatedAt: string | null;
}

/** The Game Master's; an empty recap clears it. */
export async function updatePlayersRecap(
  worldId: string,
  recap: string,
): Promise<PlayersRecap> {
  const data = await postGraphQL<{ updateWorldPlayersRecap: PlayersRecap }>(
    `
      mutation UpdateWorldPlayersRecap($worldId: UUID!, $recap: String!) {
        updateWorldPlayersRecap(worldId: $worldId, recap: $recap) {
          id
          playersRecap
          playersRecapHtml
          playersRecapUpdatedAt
        }
      }
    `,
    { worldId, recap },
  );
  return data.updateWorldPlayersRecap;
}
