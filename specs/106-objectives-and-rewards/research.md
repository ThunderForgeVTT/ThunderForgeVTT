# Research: Objectives, Rewards and Where Things Came From

Decisions behind the plan, from a survey of the code on 2026-12-13 (on
`main` at `cdf788ba`, spec 105 landed). Paths are relative to the
repository root; server paths to `crates/thunderforge-server/src/`.

## What exists today (the facts the decisions rest on)

- **No objective of any kind.** Spec 020 found none and built Genie's
  puzzle-clock rewards inside Genie. A repo-wide search finds nothing else.
- **Reveals** (`auth/reveals.rs`, `graphql/reveals.rs`, table
  `world_reveals`): one row per thing shown, `to_actor_id` NULL for the
  party. Targets are `actor` and `lore_entry`, kept honest by
  `world_reveals_one_target` and `world_reveals_once`. `LinkReader`
  (`markdown/links.rs`) loads the same rows to decide what a reader sees.
- **Viewer** (`auth/viewer.rs`): every read is answered for a `Viewer`,
  which may be a Game Master seeing the world as a player; every mutation
  under view-as is refused by `ViewAsGuard`.
- **Links** (`markdown/links.rs`, 980 lines): `LinkTarget` (lore, actor,
  item, ability, scene), `LinkSource` (lore, actor, item, scene),
  writer-resolved `save_links`, reader-filtered `render_links`.
  `graphql/backlinks.rs` lists sources of every kind per reader. The file
  is 20 lines from the 1000-line limit.
- **World events** (`world_events.rs`): `record_world_event` inserts a
  `world_events` row and notifies; codes run to 43. The
  `worldEventsCreated` subscription sends every row's payload to every
  member of the world, unfiltered, so a payload must never carry what a
  member may not see. Chat (code 17) already sends a nudge and lets the
  client refetch.
- **Inventory** (`graphql/mutations_inventory.rs`): one row per
  `(actor_id, item_id)`, quantity merged by `upsert_inventory_entry`,
  called by manual add and by pickup (`mutations_pickup.rs`). Nothing
  records how a row came to be, beyond `created_by`.
- **Character numbers** live in `world_actor_system_data` slots
  (`resource_data`, `trait_data`, ...). `combat/hit_points.rs` shows the
  write: lock the row, change the JSON, `validate_actor_system_data`,
  write the slot, then `EVENT_CODE_ACTOR_SHEET_CHANGED` after commit.
- **What systems declare**: 5e keeps coins at `resource_data.coins.{cp,
  sp,ep,gp,pp}` and experience at `trait_data.experience`; Roll for Shoes
  XP at `resource_data.xp`; Blades in the Dark coin at
  `resource_data.coin` (max 4). No manifest names any of these as a
  currency or as something earned. Shared code may not name a system
  (`scripts/check-system-registry`), so the server cannot hard-code them.
- **Manifest blocks** are read per system from `system.json` with a cache
  (`combat/manifest.rs`), with the schema in
  `crates/thunderforge-pack-system-spec`.
- **Sessions** are not numbered anywhere: `worlds` holds notes and a
  recap, not a session record.
- **The play dock** (`components/world/PlayDock/WorldDock.tsx`,
  `pages/world/useDockSections.tsx`) holds the play view's panels.

## R1. Objectives are their own tables, not a kind of lore

**Decision.** `world_objectives` and `world_objective_tasks`. Text is
Markdown with `[[links]]`, rendered by the server like lore.

**Why.** An objective has a status, sub-tasks and rewards; a lore entry
has revisions, nesting and per-entry editing permissions. Sharing a table
would give each the other's columns and rules.

**Rejected.** A lore entry with an "objective" flag: lore's Viewer/Editor
permissions would then decide who sees an objective, which is the
reveal's job here, and lore's tree has no place for status.

## R2. Who sees what: reveals, extended

**Decision.**
- `world_reveals` gains `target_objective_id` and
  `target_objective_task_id`, and the target kinds `objective` and
  `objective_task`. `RevealTarget` gains both; the `reveal` mutation and
  `withdrawReveal` serve them with no new API.
- **An objective** is seen by whoever runs the world, and by a player
  when it is revealed to the party or to a character they hold. There is
  no `hidden` column: every objective starts hidden (FR-007).
- **A sub-task** is seen by whoever sees its objective, unless it is
  marked hidden; then only when it is revealed to the party or to a
  character the player holds.
- One module, `auth/objective_visibility.rs`, builds an `ObjectiveSight`
  (the objective and sub-task ids a viewer may see in a world) once per
  read. Every list, single read, search, log, link and backlink goes
  through it. A hidden objective answers "not found".

**Why.** Spec 105 settled party-or-chosen-characters and withdrawal;
objectives and sub-tasks are two more things that can be shown.

## R3. Progress and settling hidden sub-tasks

**Decision.** `setObjectiveStatus(objectiveId, status)` and
`settleObjectiveTask(taskId, status, show)` are the Game Master's alone
(FR-014). For a hidden sub-task, `show` defaults to true when it is
cleared and false when it fails (FR-016); true adds a party reveal of the
sub-task, which players only see where they see the objective. Reopening
(status back to ACTIVE or OPEN) is the same mutation, recorded as a
reopening. Completing an objective leaves its sub-tasks as they are
(FR-015).

## R4. Live updates carry no secrets

**Decision.** A new event code, `EVENT_CODE_OBJECTIVES_CHANGED = 44`,
payload `{"action": "changed"}`, with no ids or titles. Every client
holding the world's subscription refetches its own visibility-filtered
view: the play panel, the Objectives page, the player's home and the log.

**Why.** The subscription sends payloads to every member unfiltered
(see above). An id would tell a player that a particular hidden thing
changed; a bare nudge tells them only that something did, the same as
chat's nudge already does.

## R5. The activity log sits on the event record

**Decision.** `world_objective_log`, one row per step, each holding the
`world_events.id` recorded for it in the same transaction. A row
snapshots the objective's and sub-task's titles, names its characters
(`actor_ids`) and a plain detail ("200 gp shared among 4"). There is no
update or delete path; deleting an objective sets its log rows'
`objective_id` to NULL and keeps the snapshot.

**What a player sees**, decided by `ObjectiveSight` (FR-030):
- steps of objectives and sub-tasks they may see now, except "written"
  and "withdrawn", which only the Game Master sees;
- grants and revocations they were a recipient of, with the objective's
  title only if they may see the objective ("a reward from the Game
  Master" otherwise, US6 scenario 4).

A character's log (FR-028) is the world's log narrowed to rows naming
that character, or about an objective shown to it.

**Sessions.** The world records no sessions, so entries carry their date
and time only. FR-026's "where the world records one" stays true with
none; a later sessions feature can add a column.

## R6. What a system can reward: a `rewards` manifest block

**Decision.** `system.json` gains an optional block:

```json
"rewards": {
  "currency": [
    { "id": "gp", "label": "Gold pieces", "short": "gp", "slot": "resourceData", "path": "coins.gp" }
  ],
  "advancement": [
    { "id": "xp", "label": "Experience points", "short": "XP", "slot": "traitData", "path": "experience" }
  ]
}
```

- The schema goes in `thunderforge-pack-system-spec` (`rewards.rs`) with
  install-time validation. 5e, Roll for Shoes and Blades in the Dark
  declare theirs; `packs/systems/README.md` documents the block.
- The server reads it like `combat/manifest.rs`, cached per system.
- `rewardUnits(worldId)` gives the web what to offer. With none declared
  the web offers items, boons and text only (FR-018).

**Why.** Shared code may not name a system, and Spec 020 rejected
inventing a shared currency. The manifest already says where a system
keeps its numbers.

## R7. Granting is one transaction that applies and records

**Decision** (Q3): `grantReward` runs one database transaction:
1. Check the granter runs the world, the recipients are characters of
   it, the item exists, the unit is declared, the world is not paused.
2. For each recipient: an item is upserted into the inventory with an
   inventory movement of reason `reward`; a currency or advancement amount
   is added to the declared path. The system-data row is locked
   `FOR UPDATE` and validated as the hit-point write does. A boon or text
   writes nothing to the character.
3. The grant row, one receipt per recipient, a log row and its world
   event.

After commit: `EVENT_CODE_ACTOR_SHEET_CHANGED` per character whose sheet
changed, then `EVENT_CODE_OBJECTIVES_CHANGED`. A failure anywhere rolls
all of it back, and the Game Master is told why (a missing sheet, a value
over a declared maximum).

**Split** (FR-020): `EACH` gives every recipient the amount; `SHARED`
gives `amount / n`, and the remainder one each to the first recipients in
the order the Game Master listed them. The web shows the split before
confirming. An item's quantity is split the same way.

**Once** (FR-023): a partial unique index on `planned_reward_id WHERE
revoked_at IS NULL`. Granting again is refused with the recipients'
names; after a revocation the planned reward may be granted again.

## R8. Revoking takes back what is there

**Decision.** `revokeRewardGrant(grantId)`, one transaction: per receipt,
an item's quantity is reduced by up to what was received and is still
held (a movement of reason `revoked`); an amount is reduced by up to what
was received, never below zero. Each receipt records `taken_back` and
`shortfall`; the response names the shortfalls (FR-024). The grant is
marked revoked, never deleted.

## R9. Tracing: inventory movements

**Decision.** `world_inventory_movements`: actor, item, item name,
signed quantity, reason (`reward`, `added`, `picked_up`, `revoked`), the
grant if any, who and when. `upsert_inventory_entry` takes the reason, so
manual add and pickup record theirs; rewards and revocations record
theirs.

- `inventoryOrigins(actorId)` gives a character's movements, newest
  first, under `ObjectiveSight` (a grant's objective title only where
  visible). The inventory row's "Where from?" opens them (FR-032).
- A row with no movement reads "Received before tracing began"
  (FR-033). Nothing is back-filled.
- `itemReceipts(itemId)` lists every character who received the item and
  how: the Game Master sees all; a player sees the characters they may
  see (FR-034).
- Currency and advancement are traced through the character's log
  (FR-035), from the receipts.

**Rejected.** A column on the inventory row: a row merges every arrival
of one item, so one origin per row would be wrong after the second
arrival.

## R10. Objectives join the link model

**Decision.**
- `LinkTarget::Objective`, href `/world/{w}/objectives/{id}`, resolved
  last in `resolve_title`'s order (after scenes) and seen per
  `ObjectiveSight`. `LinkSource::Objective` and `LinkSource::ObjectiveTask`.
- `world_lore_links` gains `source_objective_id`,
  `source_objective_task_id` and `target_objective_id`; the one-source and
  one-target checks grow to include them, and `target_kind` allows
  `objective`.
- `LinkKind::Objective` in backlinks. An objective's giver and place are
  listed on the actor's, lore entry's and scene's page through the same
  `linkedFrom`, as an objective source.
- `LinkReader` moves out of `links.rs` into `markdown/link_reader.rs`, so
  both files stay under 1000 lines.

## R11. Where it shows

**Decision.**
- `/world/:id/objectives`: the destination, inside the frame, with filter
  by status and tag, and search. The Game Master writes from it.
- `/world/:id/objectives/:objectiveId`: one objective: text, giver,
  place, sub-tasks, rewards, who it was shown to, its log. The Game
  Master edits in place.
- `/world/:id/objectives/log`: the activity log.
- The frame gains an "Objectives" area (`worldAreas.ts`), for players
  only when they may see any (FR-012). The world's home gains its preview.
- The player's home gains "What we're after" (active objectives).
- The play dock gains an "Objectives" section: active first, finished
  folded away; the Game Master gets clear, fail and complete there.
- The actor page's inventory gains "Where from?" per row and a "Log"
  card; the item page gains "Received by".

## R12. Proof

**Decision.** Slice **`objectives`** (`pnpm e2e:objectives`), owning
specs prefixed `objectives-`, one per story: `objectives-write`,
`objectives-show`, `objectives-progress`, `objectives-rewards`,
`objectives-log`, `objectives-trace`, `objectives-links`. Rewards and
tracing run on a 5e world and on a Roll for Shoes world (FR-040).
Neighbours: `world-views-reveals` (reveals table), `world-views-links`
(links and backlinks), `world-views-homes` (player home),
`lore-wiki` (lore links), `item-pickup-race` (the inventory write).
Server tests cover visibility, settling, granting, splitting, revoking
and the log under view-as.

## R13. Never a Game Master

Nothing settles, suggests or grants on its own (FR-038, FR-017): no
completion on a combat's end, no reward suggestions, no generated text.
Every progress and grant mutation requires a person who runs the world.
