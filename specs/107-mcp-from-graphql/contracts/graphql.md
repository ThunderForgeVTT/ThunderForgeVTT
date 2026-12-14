# Contract: GraphQL additions

None of these are tagged `@mcp`; all are in `ACCOUNT_AND_ADMIN` except the
`aiAssisted` fields and `assistantImportLink`.

## The directive

```graphql
"Exposes this field as an MCP tool to assistants granted `scope` (spec 107).
`writes` names the content kind it writes, and where its id is when the
result has none: `lore_entry` or `lore_entry:loreEntryId`."
directive @mcp(scope: String!, writes: String) on FIELD_DEFINITION
```

Example, as it appears in `apps/thunderforge/schema.graphql`:

```graphql
createLoreEntry(worldId: UUID!, input: LoreEntryInput!): GraphQLLoreEntry! @mcp(scope: "lore:write", writes: "lore_entry")
```

## The tag on content

```graphql
type AiAssistedTag {
  "The client that first wrote it, as it named itself."
  client: String!
  "The latest client, when another has written since."
  lastClient: String
  "Whom it was written for; null once that account is gone."
  assistedFor: GraphQLUserSummary
  "People who edited it afterwards, oldest first."
  editedBy: [GraphQLUserSummary!]!
  firstAt: DateTime!
}
```

`aiAssisted: AiAssistedTag` is added to `GraphQLLoreEntry`,
`GraphQLWorldActor`, `GraphQLItem`, `GraphQLAbility`, the collection entry
type, `GraphQLObjective` and `GraphQLObjectiveTask`; resolved for whoever
may already see the content (no new visibility rule). Lore revisions gain
`viaAssistant: Boolean!`.

## Consent (web page `/connect/assistant`)

```graphql
type AssistantConsentRequest {
  id: UUID!
  clientName: String!
  redirectHost: String!          # shown so the person sees where they are sent
  requestedScopes: [AssistantScope!]!
  worlds: [AssistantWorldChoice!]!   # the person's worlds with the perspectives offered
  expiresAt: DateTime!
}
type AssistantScope { id: String!, explanation: String! }
type AssistantWorldChoice {
  worldId: UUID!
  name: String!
  gameMasterOffered: Boolean!
  characters: [GraphQLActorSummary!]!   # the person's claimed characters
}
input AssistantWorldGrantInput { worldId: UUID!, perspective: AssistantPerspective!, actorId: UUID }
enum AssistantPerspective { GAME_MASTER, CHARACTER }

assistantConsentRequest(id: UUID!): AssistantConsentRequest
approveAssistantConsent(id: UUID!, worlds: [AssistantWorldGrantInput!]!, scopes: [String!]!): String!   # the redirect URL
declineAssistantConsent(id: UUID!): String!                                                           # the redirect URL
```

Rules: signed in, request not expired or decided, the access gate allows
(FR-041), at least one world, scopes a subset of `SCOPES`, perspectives
valid (data-model), and allowed by the world's capabilities. A world is
offered as `CHARACTER` to a player only while `players_connect` is on,
and as `GAME_MASTER` (or a Game Master's character) only while
`game_masters_connect` is on. Write scopes may be granted whatever the
worlds allow; a write is checked against each world's capabilities at
call time.

## Connected assistants (page `/settings/assistants`)

```graphql
type AssistantConnection {
  id: UUID!
  clientName: String!
  scopes: [AssistantScope!]!
  worlds: [AssistantConnectionWorld!]!
  createdAt: DateTime!
  lastUsedAt: DateTime!
  recentCalls(first: Int = 20, after: String): AssistantCallPage!
  usage: AssistantUsage!
}
type AssistantConnectionWorld { worldId: UUID!, name: String!, perspective: AssistantPerspective!, character: GraphQLActorSummary }
type AssistantCall { tool: String!, outcome: String!, at: DateTime! }
type AssistantUsage { contentWrites: Int!, bytesWritten: Int!, thisMonthBytes: Int! }

myAssistantConnections: [AssistantConnection!]!
revokeAssistantConnection(id: UUID!): Boolean!
```

## World capabilities (world settings, Owner and Game Masters)

```graphql
type WorldAssistantCapabilities {
  playersConnect: Boolean!
  playersWrite: Boolean!
  gameMastersConnect: Boolean!
  gmCharacterWrite: Boolean!
  updatedBy: GraphQLUserSummary
  updatedAt: DateTime
}
input WorldAssistantCapabilitiesInput {
  playersConnect: Boolean!
  playersWrite: Boolean!
  gameMastersConnect: Boolean!
  gmCharacterWrite: Boolean!
}
# on GraphQLWorld, for members (players see what is allowed, not who set it):
assistantCapabilities: WorldAssistantCapabilities!
setWorldAssistantCapabilities(worldId: UUID!, input: WorldAssistantCapabilitiesInput!): WorldAssistantCapabilities!
```

Anyone who runs the world may set them. `playersWrite` is stored but
read as false while `playersConnect` is false. Turning a connect
capability off deletes that perspective's connection worlds for this
world; turning a write capability off refuses writes at once and keeps
reads (FR-027). Play pause does not gate it (it is world administration,
in `NOT_WORLD_SCOPED`'s administrative group).

## Operator

```graphql
assistantUsageByAccount(month: String!, first: Int, after: String): AssistantUsagePage!   # admin_user only
```

## Source material

```graphql
"A one-time link, for you alone and for 30 minutes, that opens ThunderForge's
book import with this world chosen. Open it in your browser; the book is read
there and never sent to the assistant."
assistantImportLink(worldId: UUID!): AssistantImportLink! @mcp(scope: "source:write")
type AssistantImportLink { url: String!, expiresAt: DateTime! }
```

Callable only through MCP (it reads `McpCall` from the context and refuses
without it).
