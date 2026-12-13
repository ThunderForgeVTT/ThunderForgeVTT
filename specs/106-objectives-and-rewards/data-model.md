# Data Model: Objectives, Rewards and Where Things Came From

Two additive migrations:
- `2026-12-13-100000-0000_objectives`: objectives, sub-tasks, reveal
  targets, link sources and targets, the log.
- `2026-12-13-100001-0000_rewards`: planned rewards, grants, receipts,
  inventory movements.

Every table carries `created_by` (and `updated_by` where rows change)
against `users(id)` (Constitution III). Times are `TIMESTAMPTZ`.

## world_objectives

| Column | Type | Notes |
|---|---|---|
| id | UUID PK | opaque address (FR-005) |
| world_id | UUID NOT NULL → worlds ON DELETE CASCADE | |
| title | TEXT NOT NULL | not blank |
| body | TEXT NOT NULL DEFAULT '' | Markdown with `[[links]]` |
| giver_actor_id | UUID → world_actors ON DELETE SET NULL | optional |
| place_lore_entry_id | UUID → world_lore_entries ON DELETE SET NULL | optional |
| place_scene_id | UUID → scenes ON DELETE SET NULL | optional; at most one place |
| status | VARCHAR(16) NOT NULL DEFAULT 'active' | `active`, `completed`, `failed` |
| status_changed_at / status_changed_by | TIMESTAMPTZ / UUID → users | last change of status |
| tags | TEXT[] NOT NULL DEFAULT '{}' | lower-cased, trimmed, unique |
| position | INT NOT NULL DEFAULT 0 | the Game Master's order |
| created_by, updated_by, created_at, updated_at | | |

Index: `(world_id, position)`.

**Visibility**: none of its own. Seen by whoever runs the world, and by a
player through a reveal (research R2).

**State transitions**: `active → completed | failed`, and back to
`active` (reopened). Each one writes a log row.

## world_objective_tasks

| Column | Type | Notes |
|---|---|---|
| id | UUID PK | |
| objective_id | UUID NOT NULL → world_objectives ON DELETE CASCADE | |
| title | TEXT NOT NULL | |
| body | TEXT NOT NULL DEFAULT '' | Markdown with links |
| optional | BOOL NOT NULL DEFAULT false | |
| hidden | BOOL NOT NULL DEFAULT false | seen only through its own reveal |
| status | VARCHAR(16) NOT NULL DEFAULT 'open' | `open`, `cleared`, `failed` |
| status_changed_at / status_changed_by | | |
| position | INT NOT NULL DEFAULT 0 | |
| created_by, updated_by, created_at, updated_at | | |

Sub-tasks hold no sub-tasks (FR-002).

## world_reveals (changed)

Adds `target_objective_id UUID → world_objectives ON DELETE CASCADE` and
`target_objective_task_id UUID → world_objective_tasks ON DELETE CASCADE`.
`target_kind` allows `objective` and `objective_task`. The one-target
check allows exactly one target matching the kind. The once constraint
covers all four target columns.

## world_lore_links (changed)

Adds `source_objective_id` and `source_objective_task_id` (ON DELETE
CASCADE) and `target_objective_id` (ON DELETE SET NULL). The one-source
check counts six sources. The target check allows `objective`.

## world_objective_log

| Column | Type | Notes |
|---|---|---|
| id | UUID PK | |
| world_id | UUID NOT NULL → worlds ON DELETE CASCADE | |
| world_event_id | BIGINT → world_events ON DELETE SET NULL | the event recorded with it |
| action | VARCHAR(24) NOT NULL | see below |
| objective_id | UUID → world_objectives ON DELETE SET NULL | |
| task_id | UUID → world_objective_tasks ON DELETE SET NULL | |
| grant_id | UUID → world_reward_grants ON DELETE SET NULL | added by the rewards migration |
| objective_title | TEXT NOT NULL | snapshot |
| task_title | TEXT | snapshot |
| detail | TEXT | plain words: "200 gp shared among 4" |
| actor_ids | UUID[] NOT NULL DEFAULT '{}' | characters it names |
| to_party | BOOL NOT NULL DEFAULT false | a reveal to the party |
| created_by | UUID NOT NULL → users | |
| created_at | TIMESTAMPTZ NOT NULL DEFAULT now() | |

Actions: `written`, `shown`, `withdrawn`, `task_cleared`, `task_failed`,
`task_reopened`, `completed`, `failed`, `reopened`, `granted`, `revoked`,
`deleted`. Indexes: `(world_id, created_at DESC)`, `objective_id`,
GIN on `actor_ids`. There is no update or delete path (FR-029).

## world_objective_rewards (planned)

| Column | Type | Notes |
|---|---|---|
| id | UUID PK | |
| world_id | UUID NOT NULL | |
| objective_id | UUID NOT NULL → world_objectives ON DELETE CASCADE | |
| task_id | UUID → world_objective_tasks ON DELETE CASCADE | a sub-task's reward |
| kind | VARCHAR(16) NOT NULL | `item`, `currency`, `advancement`, `boon`, `text` |
| item_id | UUID → world_items ON DELETE SET NULL | kind `item` |
| item_name | TEXT | snapshot |
| amount | INT | quantity or amount, ≥ 1 |
| unit | VARCHAR(32) | a declared currency or advancement id |
| title | TEXT | a boon's name |
| body | TEXT | a boon's or a text reward's words |
| known | BOOL NOT NULL DEFAULT false | players may see it before it is granted |
| position | INT NOT NULL DEFAULT 0 | |
| created_by, updated_by, created_at, updated_at | | |

A check enforces each kind's fields: an item needs `item_id` and
`amount`; currency and advancement need `amount` and `unit`; a boon needs
`title`; text needs `body`.

## world_reward_grants

| Column | Type | Notes |
|---|---|---|
| id | UUID PK | |
| world_id | UUID NOT NULL → worlds ON DELETE CASCADE | |
| objective_id | UUID → world_objectives ON DELETE SET NULL | |
| task_id | UUID → world_objective_tasks ON DELETE SET NULL | |
| planned_reward_id | UUID → world_objective_rewards ON DELETE SET NULL | absent: unplanned |
| objective_title | TEXT | snapshot |
| kind, item_id, item_name, amount, unit, unit_label, title, body | | as granted |
| share | VARCHAR(8) NOT NULL DEFAULT 'each' | `each` or `shared` |
| granted_by | UUID NOT NULL → users | |
| granted_at | TIMESTAMPTZ NOT NULL DEFAULT now() | |
| revoked_by / revoked_at | | set once |

Partial unique index: `planned_reward_id WHERE revoked_at IS NULL AND
planned_reward_id IS NOT NULL` (FR-023).

## world_reward_receipts

| Column | Type | Notes |
|---|---|---|
| id | UUID PK | |
| grant_id | UUID NOT NULL → world_reward_grants ON DELETE CASCADE | |
| actor_id | UUID NOT NULL → world_actors ON DELETE CASCADE | |
| actor_label | TEXT NOT NULL | snapshot |
| amount | INT NOT NULL DEFAULT 0 | what this character received (0 for boon/text) |
| taken_back | INT NOT NULL DEFAULT 0 | on revocation |
| shortfall | INT NOT NULL DEFAULT 0 | what could not be taken back |
| position | INT NOT NULL | the order the Game Master listed |

## world_inventory_movements

| Column | Type | Notes |
|---|---|---|
| id | UUID PK | |
| world_id | UUID NOT NULL | |
| actor_id | UUID NOT NULL → world_actors ON DELETE CASCADE | |
| item_id | UUID → world_items ON DELETE SET NULL | |
| item_name | TEXT NOT NULL | snapshot |
| quantity | INT NOT NULL | signed: arrivals positive |
| reason | VARCHAR(16) NOT NULL | `reward`, `added`, `picked_up`, `revoked` |
| grant_id | UUID → world_reward_grants ON DELETE SET NULL | |
| created_by | UUID NOT NULL → users | |
| created_at | TIMESTAMPTZ NOT NULL DEFAULT now() | |

Index: `(actor_id, item_id, created_at DESC)`, `item_id`.

## Manifest: `rewards` block (not a table)

`SystemRewards { currency: Vec<RewardUnit>, advancement: Vec<RewardUnit> }`,
`RewardUnit { id, label, short?, slot, path }`. `slot` is a data slot
(`resourceData`, `traitData`, ...); `path` a dotted key inside it, whose
value is an integer. Validation: ids unique within the block, known slot,
non-empty path.
