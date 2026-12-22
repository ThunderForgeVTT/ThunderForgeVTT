# Contract: GraphQL and Assistant Surface

Additions to `apps/thunderforge/schema.graphql`. Every field marked `@mcp`
is an assistant tool with the scope shown (research D13); everything else
is app-only and listed with its reason. Field descriptions in the code are
the tool descriptions and say what to pass on.

## Types

```graphql
enum ShareableKind { LOCAL_AI }

enum ShareRunMode { AT_ONCE WAITS_FOR_APPROVAL }

enum ShareTargets {
  "A member's own characters' portraits and tokens."
  OWN_CHARACTERS
  "Whatever spec 112 already lets the member change in the world."
  WHAT_THEY_MAY_CHANGE
}

enum ShareEndReason { STOPPED STOPPED_BY_GM SHARING_TURNED_OFF CONNECTION_REVOKED SHARER_LEFT }

"How a share looks to one member, now."
enum SharedGeneratorState { ONLINE OFFLINE PAUSED AT_LIMIT }

type ConnectionShareRules {
  runMode: ShareRunMode!
  dailyCap: Int          # null: no cap
  targets: ShareTargets!
  sharerFirst: Boolean!
}

"A share, as its sharer sees it."
type ConnectionShare {
  id: ID!
  kind: ShareableKind!
  connectionId: ID!
  connectionName: String!     # the key's name, the sharer's own label
  world: WorldSummary!
  rules: ConnectionShareRules!
  paused: Boolean!
  createdAt: DateTime!
  endedAt: DateTime
  endedReason: ShareEndReason
  "Recent requests through this share: who, what kind of target, state. No prompt, no picture."
  recentRequests(limit: Int = 20): [SharedRequestSummary!]!
}

type SharedRequestSummary {
  id: ID!
  askerName: String!
  targetKind: ImageTargetKind!
  state: ImageGenerationState!
  approval: SharedRequestApproval!
  createdAt: DateTime!
}

enum SharedRequestApproval { NOT_NEEDED AWAITING APPROVED DECLINED LAPSED STOPPED }

"A request waiting for the sharer's decision: the only place the sharer sees an asker's prompt."
type PendingSharedRequest {
  id: ID!
  world: WorldSummary!
  askerName: String!
  target: ImageGenerationTarget!
  targetLabel: String!        # the actor's, entry's, world's or scene's name
  prompt: String!
  negativePrompt: String!
  createdAt: DateTime!
  lapsesAt: DateTime!
}

"A share, as a member of its world sees it."
type WorldConnectionShare {
  id: ID!
  kind: ShareableKind!
  sharerName: String!
  modelLabel: String
  rules: ConnectionShareRules!
  state: SharedGeneratorState!          # for the caller
  remainingToday: Int                   # for the caller; null: no cap
  resetsAt: DateTime                    # when AT_LIMIT
  mine: Boolean!                        # the caller is the sharer
}

type WorldConnectionSharing {
  allowed: Boolean!                     # FR-030
  shares: [WorldConnectionShare!]!
}

input ConnectionShareRulesInput {
  runMode: ShareRunMode!
  dailyCap: Int
  targets: ShareTargets!
  sharerFirst: Boolean!
}

input ShareConnectionInput {
  kind: ShareableKind!
  connectionId: ID!
  worldId: ID!
  rules: ConnectionShareRulesInput!
}
```

`ImageGenerationState` gains `DECLINED` and `LAPSED`. `ImageGenerationJob`
gains `sharedRequest: SharedRequestForAsker` (`{ approval, sharerName,
declineReason }`, null for own jobs). `ImageGeneration` (the provenance
record) gains `sharedBy: String` (the sharer's name; null when own) and
`workerName` reads null for anyone but the sharer on a shared job (D12).
`ImageGenerationStatus` gains `generators: [GeneratorChoice!]!`:

```graphql
type GeneratorChoice {
  shareId: ID            # null: the caller's own generator
  label: String!         # "Your generator" or "{sharer}'s generator"
  state: SharedGeneratorState!
  remainingToday: Int
  resetsAt: DateTime
}
```

and `available` is true when the caller's own generator is connected or
any shared choice is listed, whatever its state (owner, 2026-12-22: the
Generate dialog then says why a listed generator cannot be used now:
"Limit reached, resets at …", "Paused by {sharer}"). Asking is still
refused by admission until the choice is ONLINE.

`GenerateImageInput` gains `shareId: ID` (null: own generator, spec 112
unchanged).

## Queries

| Field | Who | `@mcp` scope | Notes |
|---|---|---|---|
| `myConnectionShares(includeEnded: Boolean = false): [ConnectionShare!]!` | signed in | `images:share` | own shares only (`sharer_id = caller`) |
| `pendingSharedRequests: [PendingSharedRequest!]!` | signed in | `images:share` | awaiting the caller's decision only |
| `worldConnectionShares(worldId: ID!): WorldConnectionSharing!` | world member | `images:generate` | live shares with the world; a non-member gets the world's usual not-found |
| `imageGenerationStatus(worldId)` | unchanged + `generators` | `images:generate` | |

## Mutations

| Field | Who | `@mcp` scope | Refusals (code) |
|---|---|---|---|
| `shareConnection(input: ShareConnectionInput!): ConnectionShare!` | the connection's owner, a member of the world | `images:share` | `NOT_FOUND` "No such generator" (not yours, revoked, unknown: same words, recorded); `NOT_SHAREABLE`; `SHARING_OFF` "The Game Master turned sharing off in this world"; `ALREADY_SHARED`; `FEATURE_OFF`; world not visible: the world's usual not-found |
| `updateConnectionShare(shareId: ID!, rules: ConnectionShareRulesInput, paused: Boolean): ConnectionShare!` | the sharer | `images:share` | `NOT_FOUND` "No such share" for anyone else (recorded) |
| `stopConnectionShare(shareId: ID!): Boolean!` | the sharer | `images:share` | `NOT_FOUND` for anyone else (recorded) |
| `stopWorldConnectionShare(shareId: ID!): Boolean!` | a Game Master of the share's world | `connections:write`, `game_master_only` | `NOT_FOUND` for anyone else (recorded); ends `stopped_by_gm` and tells the sharer |
| `approveSharedRequest(sharedRequestId: ID!): SharedRequestSummary!` | the sharer | `images:share` | `NOT_FOUND` "No such request" (anyone else's, decided, lapsed: same words; recorded when not the caller's) |
| `declineSharedRequest(sharedRequestId: ID!, reason: String): SharedRequestSummary!` | the sharer | `images:share` | as approve; `REASON_TOO_LONG` (> 300) |
| `setWorldConnectionSharing(worldId: ID!, allowed: Boolean!): WorldConnectionSharing!` | a Game Master of the world | `connections:write`, `game_master_only` | `FORBIDDEN` for players; turning off ends every live share (`sharing_turned_off`) |
| `generateImage(input)` with `shareId` | a member of the share's world | `images:generate` | spec 112's, then: `NOT_FOUND` "No such shared generator" (probe, recorded); `SHARING_OFF`; `SHARE_PAUSED`; `SHARE_TARGET` (names what may be asked for); `SHARED_GENERATOR_OFFLINE`; `SHARE_DAILY_CAP` with `retryAfterSeconds`; spec 112's `ALREADY_GENERATING`, `DAILY_LIMIT` |

The sharer's stop and the Game Master's stop are two fields over one
resolver (`sharing::end`), so each tool has exactly one scope.

## Assistant reach (`mcp/reach.rs`)

| Argument | IdKind | Resolution |
|---|---|---|
| `shareId` | `ConnectionShare` | world-scoped: the share's world (live or ended) |
| `sharedRequestId` | `SharedRequest` | personal (`is_personal`): only requests whose share's `sharer_id` is the caller; anyone else's reads as an unknown id |
| `connectionId` | `OwnConnection` | account-scoped: skipped by reach; the resolver checks ownership and records a miss |

`generateImage` with both a target and a `shareId` reaches two ids in the
same world; a share in another world makes two worlds, both of which the
grant must hold, and the resolver then refuses the mismatch as
`NOT_FOUND`.

## Not on the assistant surface

None. (Principle VIII: every row above has both paths; creating and
revoking local AI keys stays the existing secrets exception of spec 112.)
