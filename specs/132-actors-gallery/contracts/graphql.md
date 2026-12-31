# GraphQL and Assistant Contract

## Part 1

```graphql
type Query {
  "Every actor the viewer may see in a world, with what a gallery shows."
  actorsGallery(worldId: UUID!): ActorsGallery!
}

type ActorsGallery {
  "The facts this world's game system has, in its own words. Drives filters."
  fields: [ActorSummaryField!]!     # { key: LEVEL|CLASS|RACE|TYPE, label }
  actors: [GalleryActor!]!
}

type GalleryActor {
  actorId: UUID!
  label: String!
  description: String
  isNpc: Boolean!
  actorType: String!
  isUnique: Boolean!
  "Whether players can see it. Null for players."
  visibleToPlayers: Boolean
  "Unassigned, and players may pick it. False when assigned."
  offered: Boolean!
  "Who plays it. Null when unassigned, or an NPC."
  player: GalleryPlayer             # { memberId, userId, username }
  mayEdit: Boolean!
  mayChangeImagery: Boolean!
  changedAt: DateTime!
  level: Int
  classes: [String!]!
  race: String
  creatureType: String
}

type Mutation {
  "Turn an unassigned player character into an NPC, or an NPC into one."
  convertActor(actorId: UUID!, isNpc: Boolean!): WorldActor!
}
```

### `convertActor`

| Case | Answer |
|---|---|
| Not signed in | the usual refusal |
| Actor missing, or hidden from the caller | "Actor not found" |
| Caller does not run the world | "Only the Game Master can turn a character into an NPC or back" |
| Play is paused | the usual refusal |
| A player holds it, to NPC | "This character belongs to a player. Free it from its player first, then turn it into an NPC." |
| Not a character or NPC | "Only characters and NPCs can be converted" |
| Already that kind | the actor, unchanged, no event |

`updateActor` with a changed `isNpc` gives the same answers, for every
caller. Without a change it behaves as before.

After commit: sheet changed (26), names changed (18), access changed (31).

### Changed under the hood

`claimActor`, `setPlayerCharacterBinding` and `setActorAvailability` lock the
actor row first. Signatures and messages stay. They, and `unclaimActor`, now
count as a change to the actor.

## Part 2

```graphql
enum AffiliationKind { HOME FACTION }

"A lore entry the viewer may read, or a text."
type ActorAffiliation { text: String!, loreEntryId: UUID, loreSlug: String }

extend type GalleryActor { homeTown: ActorAffiliation, faction: ActorAffiliation }
extend type WorldActor   { homeTown: ActorAffiliation, faction: ActorAffiliation }

"Give one of loreEntryId and text. Neither clears it."
input SetActorsAffiliationInput {
  actorIds: [UUID!]!        # 1 to 200, one world
  kind: AffiliationKind!
  loreEntryId: UUID
  text: String              # up to 120 characters
}

extend type Mutation {
  setActorsAffiliation(input: SetActorsAffiliationInput!): [UUID!]!
}
extend type Query {
  "Actors the viewer may see whose home town or faction is this entry."
  actorsOfLoreEntry(loreEntryId: UUID!): [LoreEntryActor!]!
}

type LoreEntryActor { actorId: UUID!, label: String!, isNpc: Boolean!, kind: AffiliationKind! }
```

All or nothing. Who may: those who run the world, for any actor; a player,
for the one player character they hold and no other. An entry that is
missing, in another world, unreadable, or of the wrong kind gets one and the
same answer: "Choose a place or faction from this world's lore". A hidden
actor in the list gets "Actor not found".

## Assistants (constitution VIII)

| In the app | Tool | Right |
|---|---|---|
| The gallery | `actorsGallery` | `world:read` |
| Turn into an NPC / a player character | `convertActor` | `characters:write` |
| Give to a player | `setPlayerCharacterBinding` (exists) | as today |
| Offer, stop offering | `setActorAvailability` (exists) | as today |
| Show or hide | `setActorVisibleToPlayers` (exists) | as today |
| Set home town or faction, one or several | `setActorsAffiliation` | `characters:write` |
| Who lives here | `actorsOfLoreEntry` | `world:read` |

Exceptions: grid or table and portraits on or off, one browser's display
choice; an assistant has no screen.
