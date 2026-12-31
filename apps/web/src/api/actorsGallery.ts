import { postGraphQL } from "@/api/graphqlClient";
import { WORLD_ACTOR_FIELDS } from "@/api/actors";
import type { WorldActorRecord } from "@/types/actor";

/** The facts a game system may declare, whatever it calls them. */
export type ActorSummaryKey = "LEVEL" | "CLASS" | "RACE" | "TYPE";

export interface ActorSummaryField {
  key: ActorSummaryKey;
  /** The game system's own word for it. */
  label: string;
}

export interface GalleryPlayer {
  memberId: string;
  userId: string;
  username: string;
}

/** One actor as the gallery shows it (spec 132). */
export interface GalleryActor {
  actorId: string;
  label: string;
  description: string | null;
  isNpc: boolean;
  isUnique: boolean;
  /** Null for a player: a hidden actor never reaches them at all. */
  visibleToPlayers: boolean | null;
  /** Unassigned, and players may pick it. */
  offered: boolean;
  /** Who plays it. Null when unassigned, or an NPC. */
  player: GalleryPlayer | null;
  mayEdit: boolean;
  mayChangeImagery: boolean;
  changedAt: string;
  level: number | null;
  classes: string[];
  race: string | null;
  creatureType: string | null;
}

export interface ActorsGalleryData {
  /** What this world's game system can say. A missing one has no filter. */
  fields: ActorSummaryField[];
  actors: GalleryActor[];
}

export function getActorsGallery(worldId: string): Promise<ActorsGalleryData> {
  return postGraphQL<{ actorsGallery: ActorsGalleryData }>(
    `
      query ActorsGallery($worldId: UUID!) {
        actorsGallery(worldId: $worldId) {
          fields {
            key
            label
          }
          actors {
            actorId
            label
            description
            isNpc
            isUnique
            visibleToPlayers
            offered
            player {
              memberId
              userId
              username
            }
            mayEdit
            mayChangeImagery
            changedAt
            level
            classes
            race
            creatureType
          }
        }
      }
    `,
    { worldId },
  ).then((data) => data.actorsGallery);
}

/**
 * Game Master only. Turns an unassigned player character into an NPC, or an
 * NPC into a player character. The server refuses a character a player holds,
 * and its words say to free it first.
 */
export function convertActor(
  actorId: string,
  isNpc: boolean,
): Promise<WorldActorRecord> {
  return postGraphQL<{ convertActor: WorldActorRecord }>(
    `
      mutation ConvertActor($actorId: UUID!, $isNpc: Boolean!) {
        convertActor(actorId: $actorId, isNpc: $isNpc) {
          ${WORLD_ACTOR_FIELDS}
        }
      }
    `,
    { actorId, isNpc },
  ).then((data) => data.convertActor);
}
