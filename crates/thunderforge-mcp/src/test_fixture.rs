//! The SDL every unit test reads: tagged and untagged root fields, custom
//! root names, enums, nested inputs, lists, `JSON` and `Upload`.

pub const FIXTURE_SDL: &str = r#"
directive @mcp(scope: String!, writes: String) on FIELD_DEFINITION

scalar UUID
scalar JSON
scalar Upload

"A kind of lore entry."
enum LoreKind {
  PLACE
  PERSON
  THING
}

type User {
  id: UUID!
  displayName: String!
}

type World {
  id: UUID!
  name: String!
  owner: User!
}

type Revision {
  id: UUID!
  body: String!
}

type Tagless {
  child: World
}

type LoreEntry {
  id: UUID!
  title: String!
  kind: LoreKind!
  tags: [String!]!
  world: World!
  author: User
  links(first: Int!): [LoreEntry!]!
  summary(maxLength: Int!): String!
  revisions(first: Int): [Revision!]!
  tagless: Tagless
}

type LoreEntryPage {
  nodes: [LoreEntry!]!
  nextCursor: String
}

input PositionInput {
  x: Float!
  y: Float!
}

input LoreEntryInput {
  "The entry's title."
  title: String!
  body: String
  kind: LoreKind
  tags: [String!]
  position: PositionInput
  extra: JSON
}

type QueryRoot {
  "Lore entries in a world, newest first."
  worldLoreEntries("The world." worldId: UUID!, after: String, first: Int = 20, includeArchived: Boolean = false): LoreEntryPage! @mcp(scope: "world:read")
  loreEntry(loreEntryId: UUID!): LoreEntry @mcp(scope: "world:read")
  recentEntries(worldId: UUID!): [LoreEntry!]! @mcp(scope: "world:read")
  worldCount: Int! @mcp(scope: "world:read")
  secretThing: String!
}

type MutationRoot {
  "Creates a lore entry."
  createLoreEntry(worldId: UUID!, input: LoreEntryInput!): LoreEntry! @mcp(scope: "lore:write", writes: "lore_entry")
  setFlag(on: Boolean!, ratio: Float): Boolean!
  uploadMap(file: Upload!): Boolean!
}

type SubscriptionRoot {
  worldEvents(worldId: UUID!): String!
}

schema {
  query: QueryRoot
  mutation: MutationRoot
  subscription: SubscriptionRoot
}
"#;

/// The fixture with `extra` tagged on top: every field becomes a tool, so
/// tests can reach the untagged ones too.
pub fn fixture_with(extra_query: &str, extra_mutation: &str) -> String {
    FIXTURE_SDL
        .replace(
            "  secretThing: String!\n",
            &format!("  secretThing: String!\n{extra_query}\n"),
        )
        .replace(
            "  uploadMap(file: Upload!): Boolean!\n",
            &format!("  uploadMap(file: Upload!): Boolean!\n{extra_mutation}\n"),
        )
}
