# Contract: GraphQL changes (spec 119)

All additive. `apps/thunderforge/schema.graphql` is regenerated
(`node scripts/check-graphql-contract.mjs --schema --fix`).

## `SheetContentChange` gains

```graphql
type SheetContentLink {
  prepared: Boolean
  uses: Int
  recharge: String
  quantity: Int
  attuned: Boolean
  equipped: Boolean
  choice: String
  grantedBy: [String!]!
}

extend type SheetContentChange {
  link: SheetContentLink!
  "What the piece itself is (a spell's range, an item's weight each)."
  fields: JSON!
}
```

## The actor ability link gains

`choice: String` (the feature's choice, such as a Divine Order).

## New query, an assistant tool

```graphql
"""
The plan an import waiting for review will apply: what changes, what it
overwrites, what stays in play, what goes to the notes, and the fingerprint
acceptDndBeyondImport takes. Corrections change the plan and its fingerprint
exactly as the review's do.
"""
dndBeyondImportPlan(jobId: UUID!, corrections: JSON): SheetImportPlan!
  @mcp(scope: "characters:write")
```

- Caller: the job's owner (`own_job`), who may import onto its actor
  (`require_may_import`, plus spec 118 FR-061a for an assistant call by a
  player: the actor must be the player's claimed one).
- Refusals: `NOT_FOUND` (not the caller's job), `NOT_READY` ("This import
  is not waiting for review."), the flag being off as for every D&D Beyond
  tool.
- Reach: `("dndBeyondImportPlan", "jobId", IdKind::DndBeyondJob)`.
- `dndBeyondImportReview`'s description: "The server's reading of a sheet
  waiting for review. Ask dndBeyondImportPlan for the plan and its
  fingerprint."
- Tool count of the merged schema: 168; 170 after T090 adds
  `actorStagedLinks` and `stagedContent` as `world:read` tools (with
  `("stagedContent", "playerId", IdKind::AccountScoped)` in reach). The
  staged-content decisions stay app-only.
