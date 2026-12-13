# Data Model: A World You Can Find Your Way Around

All changes are additive Diesel migrations under
`crates/thunderforge-server/migrations/`, one directory each, with paired
`up.sql`/`down.sql`. New rows carry `created_by` provenance (Constitution
III).

## worlds (changed)

| Column | Type | Notes |
|---|---|---|
| `players_recap` | `TEXT NULL` | Markdown the GM writes for players (FR-018). Seeded from `session_notes` by the migration. |
| `players_recap_updated_at` | `TIMESTAMPTZ NULL` | Shown as "written …" on the player home. |
| `link_previews` | `BOOLEAN NOT NULL DEFAULT false` | FR-035. |

`session_notes` is unchanged in storage. Its GraphQL field resolves to
null for anyone who does not run the world.

## world_lore_entries (changed)

| Column | Type | Notes |
|---|---|---|
| `hidden` | `BOOLEAN NOT NULL DEFAULT false` | A draft or secret; seen by players only through a reveal or an explicit permission row. |

## world_reveals (new)

What the GM has shown players (FR-019, FR-020).

| Column | Type | Notes |
|---|---|---|
| `id` | `UUID PK DEFAULT gen_random_uuid()` | |
| `world_id` | `UUID NOT NULL → worlds ON DELETE CASCADE` | |
| `target_kind` | `VARCHAR(16) NOT NULL CHECK IN ('actor','lore_entry')` | |
| `target_actor_id` | `UUID NULL → world_actors ON DELETE CASCADE` | |
| `target_lore_entry_id` | `UUID NULL → world_lore_entries ON DELETE CASCADE` | |
| `to_actor_id` | `UUID NULL → world_actors ON DELETE CASCADE` | NULL = the whole party, including characters claimed later. |
| `created_by` | `UUID NOT NULL → users` | |
| `created_at` | `TIMESTAMPTZ NOT NULL DEFAULT now()` | |

- `CHECK`: exactly one target, and it matches `target_kind`.
- Unique: `(target_kind, target_actor_id, target_lore_entry_id,
  to_actor_id)`, with NULLS NOT DISTINCT, so showing something twice is a
  no-op.
- Indexes: `(world_id)`, `(to_actor_id)`, `(target_lore_entry_id)`,
  `(target_actor_id)`.
- Withdrawing deletes the row (US4 scenario 4).

## world_lore_links (changed)

Links now come from more kinds of text (FR-022, FR-023).

| Column | Change |
|---|---|
| `source_lore_entry_id` | Becomes `NULL`able. |
| `source_actor_id` | New, `UUID NULL → world_actors ON DELETE CASCADE`. |
| `source_item_id` | New, `UUID NULL → world_items ON DELETE CASCADE`. |
| `source_scene_id` | New, `UUID NULL → scenes ON DELETE CASCADE`. |
| `target_kind` | Gains `'scene'`; `target_scene_id UUID NULL → scenes ON DELETE SET NULL`. |

- `CHECK`: exactly one source column is set.
- Indexes on each new source and target column.
- A link stored `unresolved` keeps `raw_title`. That covers a target the
  writer may not see (FR-023a) and a target that never existed.

## world_images (new)

The world's look (FR-030).

| Column | Type | Notes |
|---|---|---|
| `id` | `UUID PK` | Also the storage key: `worlds/{id}.webp`, `worlds/{id}-thumb.webp`. |
| `world_id` | `UUID NOT NULL → worlds ON DELETE CASCADE` | |
| `role` | `VARCHAR(16) NOT NULL CHECK IN ('icon','header','background','map')` | |
| `uploaded_by` | `UUID NOT NULL → users` | |
| `content_type` | `TEXT NOT NULL` | Always `image/webp` after transcoding. |
| `byte_size` | `BIGINT NOT NULL` | |
| `width`, `height` | `INTEGER NOT NULL` | Lets the map viewer size itself before the image loads. |
| `created_at` | `TIMESTAMPTZ NOT NULL DEFAULT now()` | |

- Unique on `(world_id, role)`. Replacing an image inserts the new row,
  then deletes the old row and its objects, in that order.

## Visibility rules (derived, not stored)

For a `Viewer` (R6) in world W:

- **Runs W** (Owner, GM, site admin): sees everything.
- **Lore entry E**: visible if `!E.hidden`; or a reveal of E is for the
  party or for an actor the viewer holds; or the viewer has a
  `world_lore_permissions` row on E.
- **Actor A**: visible under the existing `npc_visibility` rule; or a
  reveal of A is for the party or for an actor the viewer holds.
- **Item**: visible to every member, unchanged.
- **Scene**: visible under the existing rule (`!hidden`, or the scene in
  play).
- **Link**: resolves for a reader only if its target is visible to them.
- **Backlink**: listed only if its *source* is visible to the reader.
- **World image**: visible to members; `icon`/`header` also to anyone
  when `link_previews` is on.

## Client-side entities (no storage)

- **WorldArea**: `{ key, label, icon, href, destination: boolean, group,
  visibleTo: 'gm' | 'player' | 'all' }`. These are the frame's nav
  entries, built by `worldAreas(role, counts)`.
- **HomeSection**: the stream's `StreamSection`, from
  `buildGmSections` or `buildPlayerSections`.
- **Player focus**: the actor a player's home is about, held in
  `localStorage` as `tf:world-focus:{worldId}`.
