# GraphQL Contract Changes

Additions to `apps/thunderforge/schema.graphql`, printed from the server
and checked by `scripts/check-graphql-contract.mjs`. Every read is
answered for the `Viewer` (spec 105 R6) through `ObjectiveSight`
(research R2); a thing the viewer may not see answers "not found" or is
left out. Every mutation is the Game Master's (Owner, GM, or site admin)
and is refused while play is paused or under view-as.

## Objectives (US1, US2, US3)

```graphql
enum ObjectiveStatus { ACTIVE COMPLETED FAILED }
enum ObjectiveTaskStatus { OPEN CLEARED FAILED }

type Objective {
  id: UUID!
  worldId: UUID!
  title: String!
  body: String!            # Markdown; "" for a player when empty
  bodyHtml: String!        # rendered per reader (spec 105 R8)
  giver: Backlink          # null when unset or not visible to the reader
  place: Backlink          # a lore entry or a scene, same rule
  status: ObjectiveStatus!
  statusChangedAt: DateTime
  tags: [String!]!
  position: Int!
  tasks: [ObjectiveTask!]! # only the ones the reader may see
  shownTo: [Reveal!]!      # the GM's; empty for anyone else
  secret: Boolean!         # shown to the reader's character alone
  rewards: [PlannedReward!]!   # GM: all; player: known and not yet granted
  grants: [RewardGrant!]!      # GM: all; player: their characters' receipts
  createdAt: DateTime!
  updatedAt: DateTime!
}

type ObjectiveTask {
  id: UUID!
  objectiveId: UUID!
  title: String!
  body: String!
  bodyHtml: String!
  optional: Boolean!
  hidden: Boolean!         # always false for a player
  status: ObjectiveTaskStatus!
  statusChangedAt: DateTime
  position: Int!
  shownTo: [Reveal!]!
  secret: Boolean!
}

input ObjectiveInput {
  title: String!
  body: String
  giverActorId: UUID
  placeLoreEntryId: UUID
  placeSceneId: UUID
  tags: [String!]
}

input ObjectiveTaskInput {
  title: String!
  body: String
  optional: Boolean
  hidden: Boolean
}

type Query {
  worldObjectives(worldId: UUID!, status: ObjectiveStatus, tag: String, search: String): [Objective!]!
  objective(worldId: UUID!, id: UUID!): Objective
  objectiveTags(worldId: UUID!): [String!]!
}

type Mutation {
  createObjective(worldId: UUID!, input: ObjectiveInput!): Objective!
  updateObjective(id: UUID!, input: ObjectiveInput!): Objective!
  deleteObjective(id: UUID!): Boolean!
  reorderObjectives(worldId: UUID!, ids: [UUID!]!): [Objective!]!
  addObjectiveTask(objectiveId: UUID!, input: ObjectiveTaskInput!): Objective!
  updateObjectiveTask(taskId: UUID!, input: ObjectiveTaskInput!): Objective!
  deleteObjectiveTask(taskId: UUID!): Objective!
  reorderObjectiveTasks(objectiveId: UUID!, ids: [UUID!]!): Objective!
  # complete, fail, or reopen (ACTIVE)
  setObjectiveStatus(objectiveId: UUID!, status: ObjectiveStatus!): Objective!
  # clear, fail, or reopen (OPEN). `show` only matters for a hidden
  # sub-task; absent means shown when cleared, kept hidden when failed.
  settleObjectiveTask(taskId: UUID!, status: ObjectiveTaskStatus!, show: Boolean): Objective!
}
```

## Reveals (changed)

```graphql
enum RevealTarget { ACTOR LORE_ENTRY OBJECTIVE OBJECTIVE_TASK }
```

`reveal` and `withdrawReveal` serve the new targets unchanged in shape.
Recipients of an objective or sub-task reveal are player characters of the
world, as today.

## Rewards (US4)

```graphql
enum RewardKind { ITEM CURRENCY ADVANCEMENT BOON TEXT }
enum RewardShare { EACH SHARED }

type RewardUnit { id: String!  label: String!  short: String  kind: RewardKind! }

type PlannedReward {
  id: UUID!
  objectiveId: UUID!
  taskId: UUID
  kind: RewardKind!
  itemId: UUID
  itemName: String
  amount: Int
  unit: String
  unitLabel: String
  title: String
  body: String
  known: Boolean!
  granted: Boolean!     # a grant of it stands (not revoked)
  position: Int!
}

input PlannedRewardInput {
  taskId: UUID
  kind: RewardKind!
  itemId: UUID
  amount: Int
  unit: String
  title: String
  body: String
  known: Boolean
}

type RewardReceipt { actorId: UUID!  actorLabel: String!  amount: Int!  takenBack: Int!  shortfall: Int! }

type RewardGrant {
  id: UUID!
  objectiveId: UUID          # null when the reader may not see it, or it is gone
  objectiveTitle: String     # same rule
  taskId: UUID
  plannedRewardId: UUID
  kind: RewardKind!
  itemId: UUID
  itemName: String
  amount: Int
  unit: String
  unitLabel: String
  title: String
  body: String
  share: RewardShare!
  grantedAt: DateTime!
  grantedByName: String!
  revokedAt: DateTime
  receipts: [RewardReceipt!]!   # a player sees their own characters'
}

input GrantRewardInput {
  worldId: UUID!
  plannedRewardId: UUID      # or describe an unplanned one below
  objectiveId: UUID
  taskId: UUID
  kind: RewardKind
  itemId: UUID
  amount: Int
  unit: String
  title: String
  body: String
  actorIds: [UUID!]!         # in the order the split follows
  share: RewardShare
}

type Query {
  rewardUnits(worldId: UUID!): [RewardUnit!]!
}

type Mutation {
  addPlannedReward(objectiveId: UUID!, input: PlannedRewardInput!): Objective!
  updatePlannedReward(id: UUID!, input: PlannedRewardInput!): Objective!
  removePlannedReward(id: UUID!): Objective!
  grantReward(input: GrantRewardInput!): RewardGrant!
  revokeRewardGrant(grantId: UUID!): RewardGrant!
}
```

## Activity log (US5)

```graphql
enum ObjectiveLogAction {
  WRITTEN SHOWN WITHDRAWN TASK_CLEARED TASK_FAILED TASK_REOPENED
  COMPLETED FAILED REOPENED GRANTED REVOKED DELETED
}

type ObjectiveLogEntry {
  id: UUID!
  action: ObjectiveLogAction!
  objectiveId: UUID          # null when not visible or gone
  objectiveTitle: String     # null when the reader may not see it
  taskId: UUID
  taskTitle: String
  grantId: UUID
  detail: String
  actorIds: [UUID!]!         # filtered to characters the reader may see
  toParty: Boolean!
  byName: String!
  createdAt: DateTime!
}

type ObjectiveLogPage { entries: [ObjectiveLogEntry!]!  nextBefore: DateTime }

type Query {
  # newest first, `limit` at most 100 (default 50)
  objectiveLog(worldId: UUID!, objectiveId: UUID, actorId: UUID, before: DateTime, after: DateTime, limit: Int): ObjectiveLogPage!
}
```

## Tracing (US6)

```graphql
enum InventoryMovementReason { REWARD ADDED PICKED_UP REVOKED }

type InventoryMovement {
  id: UUID!
  actorId: UUID!
  actorLabel: String!
  itemId: UUID
  itemName: String!
  quantity: Int!
  reason: InventoryMovementReason!
  grant: RewardGrant
  byName: String!
  createdAt: DateTime!
}

type Query {
  # newest first; the actor's viewers only
  inventoryOrigins(actorId: UUID!): [InventoryMovement!]!
  # who received this item and how, filtered to characters the reader may see
  itemReceipts(itemId: UUID!): [InventoryMovement!]!
}
```

## Links (US7)

```graphql
enum LinkKind { LORE_ENTRY ACTOR ITEM ABILITY SCENE OBJECTIVE }
```

`linkedFrom` on actors, lore entries, items and scenes lists objectives
that link them in text, give them (actor) or are set there (lore entry,
scene), in the reader's view. `loreLinkTargets` offers objectives to the
Game Master as link targets.

## Events

| Code | Name | Payload |
|---|---|---|
| 44 | `EVENT_CODE_OBJECTIVES_CHANGED` | `{"action":"changed"}`, nothing else (research R4) |
