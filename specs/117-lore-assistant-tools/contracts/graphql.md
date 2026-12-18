# GraphQL contract: spec 117

Every field below is tagged `@mcp`, so it is an assistant tool with the
same name. Descriptions (the doc comments) are written for an assistant.
Ids in **bold** are confined to `worldId` by the resolver and do not reach
on their own (research R3).

## Directive

```graphql
"A body: left out of an assistant's answer except on the type a read tool returns."
directive @mcpBody on FIELD_DEFINITION

type LoreEntry {
  content: String! @mcpBody
  renderedHtml: String! @mcpBody
  # … unchanged
}
```

## Queries (`world:read`)

```graphql
type Query {
  "US1"
  loreEntryById(worldId: UUID!, **id**: UUID!): LoreEntryText

  "US2: replaces searchLore for assistants"
  searchLoreEntries(worldId: UUID!, query: String!, first: Int = 20, after: String): LoreEntrySummaryPage!

  "US5"
  loreEntryIndex(
    worldId: UUID!
    imagery: LoreImageryGap
    kind: String
    **parentId**: UUID
    first: Int = 20
    after: String
  ): LoreEntrySummaryPage!

  "US6: at most 50 ids"
  loreEntriesByIds(worldId: UUID!, **ids**: [UUID!]!): LoreEntryBatch!

  "US8: toRevisionId omitted = the current text"
  loreRevisionDiff(worldId: UUID!, **fromRevisionId**: UUID!, **toRevisionId**: UUID): LoreRevisionDiff

  "US9: exactly one of heading, anchor"
  loreEntrySection(worldId: UUID!, **loreEntryId**: UUID!, heading: String, anchor: String): LoreEntrySection
}

enum LoreImageryGap { NO_COVER NO_LEAD LEAD_WITHOUT_CAPTION }

type LoreEntrySummary {
  id: UUID!  worldId: UUID!  slug: String!  title: String!  kind: String
  parentId: UUID  hidden: Boolean!  updatedAt: NaiveDateTime!
  currentRevisionId: UUID  hasCover: Boolean!  hasLead: Boolean!
  hasLeadCaption: Boolean!  coverAssetId: UUID  leadAssetId: UUID
  aliasCount: Int!
  "Search hits only: plain text around the first match."
  excerpt: String
}

type LoreEntrySummaryPage { nodes: [LoreEntrySummary!]!  nextCursor: String }
type LoreEntryBatch { entries: [LoreEntrySummary!]!  notFound: [UUID!]! }

type LoreEntryText {
  # LoreEntrySummary's fields but excerpt, and:
  content: String!  aliases: [String!]!  tags: [String!]!
  leadCaption: String  coverFocalX: Float!  coverFocalY: Float!
  fieldValues: JSON!  dateStart: LoreDate  dateEnd: LoreDate  mapPin: LoreMapPin
}

type LoreRevisionDiff {
  loreEntryId: UUID!  fromRevisionId: UUID!  toRevisionId: UUID  diff: String!
}

type LoreHeading { text: String!  level: Int!  anchor: String! }
type LoreEntrySection {
  loreEntryId: UUID!  currentRevisionId: UUID  found: Boolean!
  heading: String  level: Int  anchor: String  markdown: String
  "Every heading, when the one asked for was not found."
  headings: [LoreHeading!]!
}
```

## Mutations

```graphql
type Mutation {
  "US3 + US7. lore:write, no `writes` (the resolver tags what it saved)."
  editLoreEntry(input: EditLoreEntryInput!): LoreEditResult!

  "US4. images:generate."
  imageCandidateLink(jobId: UUID!): ImageCandidateLink!
}

input LoreReplacementInput {
  oldText: String!
  newText: String!
}
input EditLoreEntryInput {
  loreEntryId: UUID!
  baseRevisionId: UUID!
  replacements: [LoreReplacementInput!]!
  dryRun: Boolean = false
}

type LoreEditLink {
  target: String!
  entryId: UUID
  title: String
  broken: Boolean!
}
type LoreEditResult {
  loreEntryId: UUID!
  currentRevisionId: UUID
  updatedAt: NaiveDateTime!
  applied: Int!
  saved: Boolean!
  diff: String!
  addedLinks: [LoreEditLink!]!
}

type ImageCandidateLink {
  url: String!
  expiresAt: DateTime!
}
```

## Refusals

| Code                  | When                                                                           |
| --------------------- | ------------------------------------------------------------------------------ |
| `CONFLICT`            | base revision is not current (message names the current)                       |
| `LORE_EDIT_EMPTY`     | no replacements, or an empty `oldText` (names position)                        |
| `LORE_EDIT_NOT_FOUND` | an `oldText` not in the text (names position)                                  |
| `LORE_EDIT_AMBIGUOUS` | an `oldText` more than once (names position and count)                         |
| `WORLD_PLAY_PAUSED`   | paused world (edit and dry run)                                                |
| `TOO_MANY_IDS`        | more than 50 ids                                                               |
| `SECTION_AMBIGUOUS`   | heading text found more than once (names the anchors)                          |
| `BAD_REQUEST`         | section: neither or both of heading and anchor; diff: revisions of two entries |
| `JOB_UNKNOWN`         | candidate link: not the caller's job, or no waiting candidate                  |

## HTTP

`GET /api/image-candidate-links/{token}`: no credential but the token.
`200` with the picture's bytes, its image content type and
`Cache-Control: private, no-store`; any refusal is a bare `404`.

## Surface tables

- `searchLore` → `NOT_EXPOSED`, reason "Replaced for assistants by a lighter
  tool (spec 117)."
- `editLoreEntry` → `WRITES_UNTAGGED` ("A dry run writes nothing; the
  resolver tags the entry when it saves.") and `GATED_LORE`.
- `imageCandidateLink` → `WRITES_UNTAGGED` (a picture job, as the other
  image tools) and play-pause not world-scoped.
- `TOOL_NOT_REACHING`: (`loreEntryById`, `id`), (`loreEntryIndex`,
  `parentId`), (`loreEntriesByIds`, `ids`), (`loreRevisionDiff`,
  `fromRevisionId`), (`loreRevisionDiff`, `toRevisionId`),
  (`loreEntrySection`, `loreEntryId`).
