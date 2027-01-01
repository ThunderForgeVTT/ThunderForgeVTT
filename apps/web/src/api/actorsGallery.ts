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

/** A home town or a faction, as this reader may read it (spec 132). */
export interface ActorAffiliation {
  /** The lore entry's title, or what was typed. */
  text: string;
  /** Null when it is only text. */
  loreEntryId: string | null;
  loreSlug: string | null;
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
  homeTown: ActorAffiliation | null;
  faction: ActorAffiliation | null;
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
            homeTown {
              text
              loreEntryId
              loreSlug
            }
            faction {
              text
              loreEntryId
              loreSlug
            }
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

export type AffiliationKind = "HOME" | "FACTION";

/** What to set: an entry of this world's lore, a text, or nothing. */
export type AffiliationValue =
  { loreEntryId: string } | { text: string } | null;

/**
 * Sets the home town or the faction of 1 to 200 actors, all or none of them.
 * A Game Master may for any actor; a player for the character they play.
 */
export function setActorsAffiliation(
  actorIds: readonly string[],
  kind: AffiliationKind,
  value: AffiliationValue,
): Promise<string[]> {
  return postGraphQL<{ setActorsAffiliation: string[] }>(
    `
      mutation SetActorsAffiliation($input: SetActorsAffiliationInput!) {
        setActorsAffiliation(input: $input)
      }
    `,
    { input: { actorIds, kind, ...value } },
  ).then((data) => data.setActorsAffiliation);
}

export interface LoreEntryActor {
  actorId: string;
  label: string;
  isNpc: boolean;
  kind: AffiliationKind;
}

/** Who lives in this place, or belongs to this faction, as the reader sees. */
export function getActorsOfLoreEntry(
  loreEntryId: string,
): Promise<LoreEntryActor[]> {
  return postGraphQL<{ actorsOfLoreEntry: LoreEntryActor[] }>(
    `
      query ActorsOfLoreEntry($loreEntryId: UUID!) {
        actorsOfLoreEntry(loreEntryId: $loreEntryId) {
          actorId
          label
          isNpc
          kind
        }
      }
    `,
    { loreEntryId },
  ).then((data) => data.actorsOfLoreEntry);
}

/** One actor's home town and faction, or null where it can have neither. */
export type ActorBelonging = Pick<GalleryActor, "homeTown" | "faction">;

/**
 * Read from the gallery, which answers for the whole world in one go, rather
 * than once per actor.
 */
export function getActorBelonging(
  worldId: string,
  actorId: string,
): Promise<ActorBelonging | null> {
  type Row = ActorBelonging & { actorId: string };
  return postGraphQL<{ actorsGallery: { actors: Row[] } }>(
    `
      query ActorBelonging($worldId: UUID!) {
        actorsGallery(worldId: $worldId) {
          actors {
            actorId
            homeTown { text loreEntryId loreSlug }
            faction { text loreEntryId loreSlug }
          }
        }
      }
    `,
    { worldId },
  ).then(
    (data) =>
      data.actorsGallery.actors.find((row) => row.actorId === actorId) ?? null,
  );
}
