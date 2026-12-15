# GraphQL Contract: Lore as a Wiki

Additions only; nothing existing changes shape. Every field answers for
the reader: a player gets only what they may see (FR-034), and secret
blocks they may not see are absent from every string (FR-028).

## US1 — Book look

```graphql
type GraphQLLoreEntry {
  # existing fields …
  cover: LoreImage            # null when none
  lead: LoreLeadImage         # null when none
  dropCap: Boolean!
}

type LoreImage {
  assetId: UUID!
  url: String!                # /lore-assets/{id}
  thumbnailUrl: String!       # /lore-assets/{id}/thumb
  focalX: Float!              # 0..1
  focalY: Float!
}

type LoreLeadImage {
  assetId: UUID!
  url: String!
  thumbnailUrl: String!
  caption: String
}

input LoreEntryImageryInput {
  loreEntryId: UUID!
  coverAssetId: UUID          # null clears
  coverFocalX: Float
  coverFocalY: Float
  leadAssetId: UUID           # null clears
  leadCaption: String
  dropCap: Boolean
}

type Mutation {
  # @mcp(scope: "lore:write", writes: "lore_entry")
  setLoreEntryImagery(input: LoreEntryImageryInput!): GraphQLLoreEntry!
}
```

Omitted input fields are unchanged; an explicit `null` asset clears it.
Rendered HTML wraps document blocks in
`<aside class="lore-doc lore-doc-{letter|notice|handout}" data-doc="{n}">`.

## US2 — Wiki structure

```graphql
type GraphQLLoreEntry {
  aliases: [LoreAlias!]!
}

type LoreAlias { id: UUID!  alias: String! }

type LoreLinkPreview {
  loreEntryId: UUID!
  title: String!
  excerpt: String!            # opening ~240 chars of the reader's text
  cover: LoreImage
}

type LoreUpkeep {
  wanted: [LoreWantedTitle!]!
  orphans: [GraphQLLoreEntry!]!
  staleDrafts: [GraphQLLoreEntry!]!
  duplicateTitles: [LoreDuplicateTitle!]!
}

type LoreWantedTitle { title: String!  askedBy: [GraphQLLoreEntry!]! }
type LoreDuplicateTitle { title: String!  entries: [GraphQLLoreEntry!]! }

type LoreMention {
  sourceEntry: GraphQLLoreEntry!
  occurrence: Int!            # nth unlinked mention in the source's text
  sentence: String!
  expectedRevisionId: UUID!
}

input LinkLoreMentionInput {
  sourceEntryId: UUID!
  targetEntryId: UUID!
  occurrence: Int!
  expectedCurrentRevisionId: UUID!
}

type Query {
  loreLinkPreview(worldId: UUID!, loreEntryId: UUID!): LoreLinkPreview    # world:read
  loreUpkeep(worldId: UUID!): LoreUpkeep!                                 # world:read; GM only
  loreUnlinkedMentions(loreEntryId: UUID!): [LoreMention!]!               # world:read; GM only
}

type Mutation {
  addLoreAlias(loreEntryId: UUID!, alias: String!): LoreAlias!           # lore:write
  removeLoreAlias(aliasId: UUID!): Boolean!                              # content:delete
  linkLoreMention(input: LinkLoreMentionInput!): GraphQLLoreEntry!       # lore:write, lore_entry (the source)
}
```

Rendered HTML: an unresolved link is
`<a class="lore-link-missing" data-title="…" href="#">` for readers who
may create entries in the world, and plain words for anyone else. Headings
carry ids.

## US3 — Infoboxes

```graphql
type GraphQLLoreEntry {
  kind: String                # built-in key or custom kind id
  infobox: LoreInfobox        # null without a kind
}

type LoreInfobox {
  kindName: String!
  fields: [LoreInfoboxField!]!   # Game-Master-only fields absent for players
}

type LoreInfoboxField {
  key: String!
  label: String!
  value: String               # raw, for editing (editors only; null for readers who may not edit)
  valueHtml: String!          # rendered, links resolved for the reader
  gmOnly: Boolean!
}

type LoreKind {
  id: String!                 # built-in key or UUID
  name: String!
  builtIn: Boolean!
  fields: [LoreKindField!]!
}

type LoreKindField { key: String!  label: String!  gmOnly: Boolean! }

input LoreKindFieldInput { key: String  label: String!  gmOnly: Boolean! }

type Query {
  worldLoreKinds(worldId: UUID!): [LoreKind!]!                           # world:read
}

type Mutation {
  createLoreKind(worldId: UUID!, name: String!, fields: [LoreKindFieldInput!]!): LoreKind!   # lore:write
  updateLoreKind(id: UUID!, name: String!, fields: [LoreKindFieldInput!]!): LoreKind!        # lore:write
  deleteLoreKind(id: UUID!): Boolean!                                                        # content:delete
  setLoreEntryKind(loreEntryId: UUID!, kind: String, fieldValues: JSON!): GraphQLLoreEntry!  # lore:write, lore_entry
}
```

## US4 — Secrets

```graphql
enum RevealTargetKind { # existing values …
  LORE_SECRET
}

input RevealInput { # existing reveal arguments gain:
  secretKey: String           # required for LORE_SECRET
}

type GraphQLLoreEntry {
  secrets: [LoreSecret!]!     # Game Master only; empty for players
  myNote: String              # the caller's own note
}

type LoreSecret {
  key: String!
  excerpt: String!
  shownTo: [ShownTo!]!        # as entries' shownTo
  log: [RevealLogEntry!]!
}

type RevealLogEntry { action: String!  toActorLabel: String  byUsername: String!  at: DateTime! }

type Mutation {
  setMyLoreNote(loreEntryId: UUID!, body: String!): String!   # lore:write
}
```

`reveal` / `withdrawReveal` keep their signatures and take an optional
`secretKey`; they stay Game Master only and are not tools.

## US5 — Time and place

```graphql
type WorldCalendar {
  months: [CalendarMonth!]!
  eras: [CalendarEra!]!
  isDefault: Boolean!
}
type CalendarMonth { name: String!  days: Int! }
type CalendarEra { name: String!  startYear: Int! }

type LoreDate { year: Int!  month: Int  day: Int }

type GraphQLLoreEntry {
  dateStart: LoreDate
  dateEnd: LoreDate
  mapPin: LoreMapPin
  lastCameUpIn: SessionRecapRef
}

type LoreMapPin { x: Float!  y: Float! }
type SessionRecapRef { id: UUID!  number: Int!  title: String! }

type SessionRecap {
  id: UUID!  number: Int!  title: String!  playedOn: NaiveDate
  body: String!  bodyHtml: String!
}

input CalendarInput { months: [CalendarMonthInput!]!  eras: [CalendarEraInput!]! }
input CalendarMonthInput { name: String!  days: Int! }
input CalendarEraInput { name: String!  startYear: Int! }
input LoreDateInput { year: Int!  month: Int  day: Int }

type Query {
  worldCalendar(worldId: UUID!): WorldCalendar!               # world:read
  worldSessionRecaps(worldId: UUID!): [SessionRecap!]!        # world:read
}

type Mutation {
  setWorldCalendar(worldId: UUID!, input: CalendarInput!): WorldCalendar!                                  # lore:write; GM only
  setLoreEntryDate(loreEntryId: UUID!, start: LoreDateInput, end: LoreDateInput): GraphQLLoreEntry!        # lore:write, lore_entry
  setLoreMapPin(loreEntryId: UUID!, x: Float!, y: Float!): GraphQLLoreEntry!                               # lore:write, lore_entry
  removeLoreMapPin(loreEntryId: UUID!): Boolean!                                                           # content:delete
  createSessionRecap(worldId: UUID!, title: String!, body: String!, playedOn: NaiveDate): SessionRecap!     # lore:write; GM only
  updateSessionRecap(id: UUID!, title: String!, body: String!, playedOn: NaiveDate): SessionRecap!         # lore:write; GM only
  deleteSessionRecap(id: UUID!): Boolean!                                                                  # content:delete; GM only
}
```

New argument names reach needs (spec 107): `aliasId`, `sourceEntryId`,
`targetEntryId` (lore entries), and a bare `id` for `updateLoreKind`,
`deleteLoreKind` (kind) and `updateSessionRecap`, `deleteSessionRecap`
(recap). Each joins reach's tables with its world lookup.
