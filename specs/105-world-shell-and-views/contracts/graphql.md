# GraphQL Contract Changes

These are additions and changes to `apps/thunderforge/schema.graphql`,
which is printed from the server and checked by
`scripts/check-graphql-contract.mjs`. Every read goes through the
`Viewer` of R6. Under a view-as request, every mutation is refused with
"Viewing as a player: changes are off".

## World

```graphql
type World {
  # changed: null unless the viewer runs the world
  sessionNotes: String
  # new
  playersRecap: String
  playersRecapHtml: String          # server-rendered, links per R8
  playersRecapUpdatedAt: DateTime
  linkPreviews: Boolean!
  images: WorldImages!
}

type WorldImages { icon: WorldImage  header: WorldImage  background: WorldImage  map: WorldImage }
type WorldImage { id: ID!  url: String!  thumbUrl: String!  width: Int!  height: Int! }

enum WorldImageRole { ICON HEADER BACKGROUND MAP }

type Mutation {
  updateWorldPlayersRecap(worldId: ID!, recap: String!): World!          # GM
  setWorldLinkPreviews(worldId: ID!, enabled: Boolean!): World!          # GM
  uploadWorldImage(worldId: ID!, role: WorldImageRole!, file: Upload!): WorldImage!   # GM
  removeWorldImage(worldId: ID!, role: WorldImageRole!): Boolean!        # GM
}
```

## Lore

```graphql
type LoreEntry {
  hidden: Boolean!                 # new
  shownTo: [Reveal!]!              # new; empty for non-GM viewers
  linkedFrom: [Backlink!]!         # changed: every source kind, filtered by viewer
}

type Backlink { kind: LinkKind!  id: ID!  title: String!  href: String! }
enum LinkKind { LORE_ENTRY ACTOR ITEM SCENE ABILITY }

type LoreSearchHit { entry: LoreEntry!  excerpt: String! }

type Query {
  # changed: `slug` accepts an entry id or a legacy slug
  loreEntry(worldId: ID!, slug: String!): LoreEntry
  # new: title and body, visibility-filtered, at most 50
  searchLore(worldId: ID!, query: String!): [LoreSearchHit!]!
}

type Mutation {
  setLoreEntryHidden(loreEntryId: ID!, hidden: Boolean!): LoreEntry!   # GM
  # existing createLoreEntry gains: hidden: Boolean (default false)
}
```

## Reveals (US4)

```graphql
type Reveal {
  id: ID!
  targetKind: RevealTarget!
  targetId: ID!
  toActor: WorldActor              # null = the whole party
  createdAt: DateTime!
}
enum RevealTarget { ACTOR LORE_ENTRY }

type Query {
  # what one character has been shown: party reveals plus its own
  actorKnowledge(worldId: ID!, actorId: ID!): ActorKnowledge!
}
type ActorKnowledge { met: [WorldActor!]!  knows: [LoreEntry!]!  secretIds: [ID!]! }

type Mutation {
  # GM. toActorIds empty or absent = the party
  reveal(worldId: ID!, target: RevealTarget!, targetId: ID!, toActorIds: [ID!]): [Reveal!]!
  withdrawReveal(revealId: ID!): Boolean!
}
```

`actorKnowledge` requires that the viewer holds the actor, or runs the
world.

## Player home

```graphql
type Query {
  # the player characters the viewer holds in this world, claim first
  myCharacters(worldId: ID!): [WorldActor!]!
}
```

## Cross-kind links (US5)

```graphql
type WorldActor { descriptionHtml: String  linkedFrom: [Backlink!]!  carries: [InventoryRow!]! }  # loreLinkedFrom kept, deprecated
type Item       { descriptionHtml: String  linkedFrom: [Backlink!]!  carriedBy: [WorldActor!]! }  # linkedFromLore kept, deprecated
type Ability    { linkedFrom: [Backlink!]! }
type Scene      { linkedFrom: [Backlink!]!  appearing: [WorldActor!]! }
```

`loreLinkTargets(worldId, prefix)` filters by the writer's view and adds
scenes and hidden lore entries for the GM only.

## HTTP

| Route | Behaviour |
|---|---|
| `GET /world-assets/{id}`, `/world-assets/{id}/thumb` | Member only; `icon`/`header` public when `link_previews`. Range-capable, like `/lore-assets`. |
| `GET /world/{uuid}/*` (HTML) | Plain `index.html`, or with og tags rewritten when `link_previews` (R11). Always `X-Robots-Tag: noindex, nofollow`. |
| Request header `X-Tf-View-As: <userId>` | Honoured only for a caller who runs that world (R6). |
