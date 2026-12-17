# GraphQL Contract: Lore That Links Itself

Every field below is also an assistant tool through its `@mcp` tag (spec
107). "Runs the world" means `require_runs_world`, as `linkLoreMention`.
Every write is refused while the world's play is paused (FR-032) and
announces a lore event after commit ([world-events.md](world-events.md)).

## Types

```graphql
type LoreAutoLink {
  target: LoreEntry!
  words: String!
  "True when the entry's current revision made this link: the editor's \"Linked N names\" count."
  madeInCurrentRevision: Boolean!
}

# As built: root queries rather than fields on LoreEntry and World, so the
# MCP surface offers them as tools (a field on a type is not a tool).
#   loreAutoLinks(loreEntryId: UUID!): [LoreAutoLink!]!   Editors only; empty for others
#   loreAutoLink(worldId: UUID!): Boolean!                 any member

type LoreLinkProposal {
  target: LoreEntry!
  "The target's id, for an assistant that reads one level deep."
  targetId: UUID!
  words: String!
  sentence: String!
}
type LoreLinkProposalGroup {
  sourceEntry: LoreEntry!
  expectedRevisionId: UUID
  proposals: [LoreLinkProposal!]!
}

input LoreProposalDecision {
  sourceEntryId: UUID!
  expectedRevisionId: UUID
  acceptTargetIds: [UUID!]!
  rejectTargetIds: [UUID!]!
}
enum LoreProposalOutcome {
  LINKED
  CHANGED_SINCE
  NOTHING_TO_DO
}
type LoreProposalResult {
  sourceEntryId: UUID!
  outcome: LoreProposalOutcome!
  linked: Int!
}

# As built: no enum. A built-in type is named by its lower-case key
# (member_of, ally_of, enemy_of, located_in, parent_of, rules, worships,
# serves) in the same `type: String!` argument a world type's id goes in.

type LoreRelationshipType {
  "A built-in key in lower case, or a world type's id."
  key: String!
  forward: String!
  reverse: String
  bothWays: Boolean!
  builtIn: Boolean!
  retired: Boolean!
}

type LoreRelationship {
  id: UUID!
  source: LoreEntry!
  target: LoreEntry!
  type: LoreRelationshipType!
  note: String
  "Present only for whoever runs the world."
  gmOnly: Boolean
  aiAssisted: Boolean!
}

type LoreEntryRelationship {
  relationship: LoreRelationship!
  "The wording as read from the entry asked about."
  wording: String!
  other: LoreEntry!
}

type LoreGraphNode {
  entry: LoreEntry!
  kind: String
}
type LoreGraph {
  nodes: [LoreGraphNode!]!
  edges: [LoreRelationship!]!
  "Types used by the edges this reader sees (FR-039)."
  types: [LoreRelationshipType!]!
}

enum LoreImportOutcome {
  CREATED
  UPDATED
  UNCHANGED
  SKIPPED_EDITED
  TITLE_CLASH
}
type LoreImportResult {
  outcome: LoreImportOutcome!
  entry: LoreEntry
  recap: SessionRecap
  "For SKIPPED_EDITED: who saved last."
  lastEditedBy: String
  "Aliases or tags not added, with the reason."
  notes: [String!]!
}
type LoreImportLinkReport {
  entriesChanged: Int!
  unresolvedPaths: [String!]!
}
```

## Queries

| field                                                                                                   | scope        | who                 | answer                           |
| ------------------------------------------------------------------------------------------------------- | ------------ | ------------------- | -------------------------------- |
| `loreLinkProposals(worldId: UUID!): [LoreLinkProposalGroup!]!`                                          | `world:read` | runs the world      | R5; groups with ≥ 1 proposal     |
| `loreEntryRelationships(loreEntryId: UUID!): [LoreEntryRelationship!]!`                                 | `world:read` | may see the entry   | both directions, reader-filtered |
| `worldLoreGraph(worldId: UUID!): LoreGraph!`                                                            | `world:read` | member              | reader-filtered                  |
| `worldLoreRelationshipTypes(worldId: UUID!, includeRetired: Boolean = false): [LoreRelationshipType!]!` | `world:read` | member              | built-in then world types        |
| `loreImportSource(worldId: UUID!, source: String!, path: String!): LoreEntry`                           | `world:read` | runs the world      | the entry a path became, or null |
| `loreAutoLink(worldId: UUID!): Boolean!`                                                                | `world:read` | member              | FR-001's switch                  |
| `loreAutoLinks(loreEntryId: UUID!): [LoreAutoLink!]!`                                                   | `world:read` | Editor on the entry | FR-005, FR-006; empty for others |

`loreUnlinkedMentions` (spec 108) gains: refused pairs are left out.

## Mutations

| field                                                                                                                                   | scope            | who                 | notes                                                                                               |
| --------------------------------------------------------------------------------------------------------------------------------------- | ---------------- | ------------------- | --------------------------------------------------------------------------------------------------- |
| `setLoreAutoLink(worldId: UUID!, on: Boolean!): Boolean!`                                                                               | `lore:write`     | runs the world      | FR-001                                                                                              |
| `undoLoreAutoLink(loreEntryId: UUID!, targetEntryId: UUID!, expectedCurrentRevisionId: UUID): LoreEntry!`                               | `lore:write`     | Editor on the entry | FR-005; conflict as spec 012                                                                        |
| `applyLoreLinkProposals(worldId: UUID!, decisions: [LoreProposalDecision!]!): [LoreProposalResult!]!`                                   | `lore:write`     | runs the world      | FR-009, FR-010                                                                                      |
| `addLoreRelationship(input: {sourceEntryId, targetEntryId, type: String!, reversed: Boolean = false, note, gmOnly}): LoreRelationship!` | `lore:write`     | Editor on source    | `type` is a built-in key or a world type id; `reversed` picks the reverse wording (e.g. "child of") |
| `updateLoreRelationship(relationshipId: UUID!, note: String, gmOnly: Boolean): LoreRelationship!`                                       | `lore:write`     | Editor on source    | `gmOnly` only for whoever runs the world                                                            |
| `removeLoreRelationship(relationshipId: UUID!): Boolean!`                                                                               | `content:delete` | Editor on source    | as other lore removals                                                                              |
| `createLoreRelationshipType(worldId: UUID!, forward: String!, reverse: String, bothWays: Boolean!): LoreRelationshipType!`              | `lore:write`     | runs the world      | FR-035, FR-036                                                                                      |
| `updateLoreRelationshipType(typeId: UUID!, forward: String, reverse: String, bothWays: Boolean): LoreRelationshipType!`                 | `lore:write`     | runs the world      | FR-037                                                                                              |
| `retireLoreRelationshipType(typeId: UUID!, retired: Boolean!): LoreRelationshipType!`                                                   | `lore:write`     | runs the world      | FR-038                                                                                              |
| `moveLoreRelationships(fromTypeId: UUID!, toType: String!): [LoreRelationship!]!`                                                       | `lore:write`     | runs the world      | returns those left in place as duplicates                                                           |
| `deleteLoreRelationshipType(typeId: UUID!): Boolean!`                                                                                   | `content:delete` | runs the world      | refused while used                                                                                  |
| `importLorePage(input: {worldId, source, path, title, content, parentPath, hidden, tags, aliases, kind}): LoreImportResult!`            | `lore:write`     | runs the world      | R9                                                                                                  |
| `importSessionRecap(input: {worldId, source, path, title, body, playedOn}): LoreImportResult!`                                          | `lore:write`     | runs the world      | R9                                                                                                  |
| `resolveImportedLoreLinks(worldId: UUID!, source: String!): LoreImportLinkReport!`                                                      | `lore:write`     | runs the world      | R9                                                                                                  |

`createLoreEntry` and `updateLoreEntry` keep their shapes; their answers
gain nothing, and the editor reads `loreAutoLinks` and a count from the
saved entry (FR-006: the count is links made by this revision). A save too
large to scan is saved unlinked, without a note.

Writing tools with no content id in their answer (`setLoreAutoLink`, the
type mutations, `applyLoreLinkProposals`, the import mutations) are listed
with a reason in `mcp_surface_tables.rs` `WRITES_UNTAGGED`; those that write
entries tag each entry they changed themselves.

## Refusal messages (plain words, as lore's others)

- "that relationship already exists" (FR-014)
- "an entry cannot be related to itself"
- "\"<wording>\" is already a relationship type in this world"
- "that type is retired; restore it or choose another"
- "that type is still used by <n> relationships"
- "someone else saved this entry first; reload and try again"
