# GraphQL contract: spec 118

All new operations refuse with `FEATURE_DISABLED` while
`feature.dndbeyond_import` or `feature.sheet_import` is off. Errors carry an
`extensions.code`.

## The connection (UI only; none is a tool, reason R11-style "the person's own connection")

```graphql
type DndBeyondConnection {
  username: String
  savedAt: DateTime
  session: DndBeyondSessionStatus   # null when none is saved
}
type DndBeyondSessionStatus {
  savedAt: DateTime!
  lastUsedAt: DateTime
  refusedAt: DateTime                # set: D&D Beyond refused it (FR-123)
  last4: String!                     # never the value (FR-118)
}

extend type Query    { myDndBeyondConnection: DndBeyondConnection! }
extend type Mutation {
  setDndBeyondUsername(username: String!): DndBeyondConnection!   # INVALID_USERNAME
  removeDndBeyondConnection: Boolean!                              # also deletes the session
  setDndBeyondSession(session: String!): DndBeyondConnection!      # write-only; INVALID_SESSION
  removeDndBeyondSession: DndBeyondConnection!
}
```

## The import job

```graphql
enum DndBeyondImportState {
  QUEUED DOWNLOADING PARSING READY_FOR_REVIEW IMPORTING
  DONE FAILED CANCELLED EXPIRED
}
type DndBeyondImportJob {
  id: UUID!
  worldId: UUID!
  actorId: UUID
  link: String!                      # the canonical character link
  state: DndBeyondImportState!
  reasonCode: String                 # on FAILED: BAD_LINK, NOT_FOUND, NOT_A_PDF,
                                     # TOO_LARGE, TIMED_OUT, NOT_A_SHEET,
                                     # SESSION_EXPIRED, WORKER_SILENT, ...
  reasonMessage: String
  usedSession: Boolean!              # whether a saved sign-in was sent
  importId: UUID                     # on DONE
  assistantClient: String            # when an assistant started it
  createdAt: DateTime!
  stateAt: DateTime!
  reviewExpiresAt: DateTime
}
type DndBeyondImportReview {
  jobId: UUID!
  actorId: UUID!
  reading: JSON!                     # the server's reading of the sheet
  planHash: String!                  # the plan's fingerprint, no corrections
}
input AcceptDndBeyondImportInput {
  jobId: UUID!
  planHash: String!
  corrections: JSON
  overwritePlayState: [String!]! = []
  clearDescription: Boolean! = false
}

input StartDndBeyondImportInput {
  actorId: UUID!         # the target ("import as a new actor", FR-027, is deferred)
  link: String           # a character link or a direct sheet link; null: the actor's own link (resync)
}

extend type Query {
  dndBeyondImportJob(jobId: UUID!): DndBeyondImportJob!              # @mcp characters:write; the caller's own
  "The server's reading and the plan's fingerprint; plan it with sheetImportPreview (with corrections)."
  dndBeyondImportReview(jobId: UUID!): DndBeyondImportReview!        # @mcp characters:write; the caller's own
  actorDndBeyondImportJobs(actorId: UUID!): [DndBeyondImportJob!]!    # @mcp characters:write; the caller's own, newest first
  actorDndBeyondLink(actorId: UUID!): String                         # @mcp characters:write; GM or the holder (FR-100)
}
extend type Mutation {
  startDndBeyondImport(input: StartDndBeyondImportInput!): DndBeyondImportJob!   # @mcp characters:write
  acceptDndBeyondImport(input: AcceptDndBeyondImportInput!): DndBeyondImportJob!  # @mcp characters:write
  cancelDndBeyondImport(jobId: UUID!): DndBeyondImportJob!             # @mcp characters:write
}
extend type Subscription {
  dndBeyondImportJobUpdated(jobId: UUID!): DndBeyondImportJob!        # the caller's own job; ends on a terminal state
}
```

Refusals of `startDndBeyondImport`: `NO_USERNAME` ("Add your D&D Beyond
username on Profile → Connections."), `BAD_LINK`, `NO_LINK` (resync of an
actor with none), `RATE_LIMITED` (with `retryAfterSeconds`),
`TOO_MANY_OPEN_JOBS`, `NOT_ALLOWED`, `SYSTEM_HAS_NO_MAPPING`.

`acceptDndBeyondImport`: `PLAN_CHANGED` when `planHash` no longer matches
the stored reading re-planned against the actor now; `NOT_ALLOWED` when an
assistant's player is not the actor's claimant (FR-061a);
`NOT_READY` unless `READY_FOR_REVIEW`.

## The actor

```graphql
extend type Query { actorDndBeyondLink(actorId: UUID!): String }   # see above; not on WorldActor, so it reaches only GM or holder
extend type Mutation {
  setActorDndBeyondLink(actorId: UUID!, link: String): String        # @mcp characters:write; GM or holder; the stored link
  deleteActor(actorId: UUID!): Boolean!                                # @mcp content:delete; GM; assistant: unheld only
  assistantSheetImportLink(actorId: UUID!): String!                    # @mcp characters:write
}
extend type ActorImportRecord {
  source: String!                  # "file" | "dndbeyond"
  dndBeyondCharacterId: String
  assistantClient: String          # set when an assistant applied it
}
```

Newly tagged existing operations: `setActorVisibleToPlayers`,
`setActorArtLocked`, `setActorAvailability`, `setPlayerCharacterBinding`
(`characters:write`), `actorImports` (`world:read`).

## Events

- `EVENT_CODE_ACTOR_ACCESS_CHANGED` (31) gains `{"action": "deleted",
  "actorId": <id>}`.
- Token deletions from `deleteActor` are announced as `deleteToken` announces
  them.
- `EVENT_CODE_SHEET_IMPORT_APPLIED` (40) is unchanged; a job's apply records
  it as a file import does.
