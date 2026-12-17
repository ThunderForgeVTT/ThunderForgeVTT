# Data Model: Lore That Links Itself

Three migrations under `crates/thunderforge-server/migrations/`, each an
`up`/`down` pair. Every new table carries `created_by` (and `updated_by`
where rows change), per constitution III.

## 1. `202612181000010000_lore_linking`

### `worlds` (altered)

| column | type | notes |
|---|---|---|
| `lore_auto_link` | `BOOLEAN NOT NULL DEFAULT true` | FR-001; on for existing worlds too |

### `world_lore_auto_links`

A link a save made (R3).

| column | type | notes |
|---|---|---|
| `lore_entry_id` | `UUID NOT NULL` → `world_lore_entries` `ON DELETE CASCADE` | the source |
| `target_lore_entry_id` | `UUID NOT NULL` → `world_lore_entries` `ON DELETE CASCADE` | |
| `words` | `TEXT NOT NULL` | the author's words inside `[[ ]]` |
| `revision_id` | `UUID NOT NULL` → `world_lore_revisions` `ON DELETE CASCADE` | the save that made it |
| `created_by` | `UUID` → `users` `ON DELETE SET NULL` | who saved (constitution III) |
| `created_at` | `TIMESTAMPTZ NOT NULL DEFAULT now()` | |

Primary key `(lore_entry_id, target_lore_entry_id)`: one automatic link per
target per entry (FR-002). Rows are dropped by the link rebuild when the
text no longer holds `[[words]]` resolving to the target.

### `world_lore_link_refusals`

| column | type | notes |
|---|---|---|
| `source_lore_entry_id` | `UUID NOT NULL` → entries `ON DELETE CASCADE` | |
| `target_lore_entry_id` | `UUID NOT NULL` → entries `ON DELETE CASCADE` | |
| `created_by` | `UUID` → `users` `ON DELETE SET NULL` | |
| `created_at` | `TIMESTAMPTZ NOT NULL DEFAULT now()` | |

Primary key on the pair. Inserted by undo and by reject (FR-005, FR-009);
`ON CONFLICT DO NOTHING`.

## 2. `202612181000020000_lore_relationships`

### `world_lore_relationship_types`

A world's own type (R6). Built-in types are code constants, never rows.

| column | type | notes |
|---|---|---|
| `id` | `UUID PRIMARY KEY` | |
| `world_id` | `UUID NOT NULL` → `worlds` `ON DELETE CASCADE` | |
| `forward` | `TEXT NOT NULL` | 1-60 characters after trim |
| `reverse` | `TEXT NULL` | null exactly when `both_ways` |
| `both_ways` | `BOOLEAN NOT NULL DEFAULT false` | changes only while unused (FR-037) |
| `retired_at` | `TIMESTAMPTZ NULL` | FR-038 |
| `created_by`, `updated_by` | `UUID` → `users` `ON DELETE SET NULL` | |
| `created_at`, `updated_at` | `TIMESTAMPTZ NOT NULL DEFAULT now()` | |

Checks: `both_ways = (reverse IS NULL)`. Unique index `(world_id,
lower(btrim(forward)))`; the write also refuses a wording equal (ignoring
case) to any other type's forward or reverse, built-in or world (FR-036).

**States**: active → retired (`retired_at` set) → active (restore); deleted
only when no relationship uses it (`ON DELETE RESTRICT` below).

### `world_lore_relationships`

| column | type | notes |
|---|---|---|
| `id` | `UUID PRIMARY KEY` | |
| `world_id` | `UUID NOT NULL` → `worlds` `ON DELETE CASCADE` | |
| `source_lore_entry_id` | `UUID NOT NULL` → entries `ON DELETE CASCADE` | FR-018 |
| `target_lore_entry_id` | `UUID NOT NULL` → entries `ON DELETE CASCADE` | |
| `builtin_type` | `TEXT NULL` | a built-in key (R6) |
| `custom_type_id` | `UUID NULL` → `world_lore_relationship_types` `ON DELETE RESTRICT` | |
| `note` | `TEXT NULL` | ≤ 280 characters |
| `gm_only` | `BOOLEAN NOT NULL DEFAULT false` | FR-016 |
| `via_assistant_write_id` | `BIGINT NULL` | AI-assisted mark (spec 107) |
| `created_by`, `updated_by` | `UUID` → `users` `ON DELETE SET NULL` | |
| `created_at`, `updated_at` | `TIMESTAMPTZ NOT NULL DEFAULT now()` | |

Checks: exactly one of `builtin_type`, `custom_type_id`;
`source_lore_entry_id <> target_lore_entry_id` (FR-014). Unique indexes on
`(source, target, builtin_type)` and `(source, target, custom_type_id)`.
For a both-ways type the write stores the smaller id as source, so A–B and
B–A are one row. For `parent_of`, "child of" is stored reversed. Indexes on
`(world_id)`, `(target_lore_entry_id)`.

Validation in the write: both entries in the same world; a retired custom
type refused for new rows; Editor on the source entry.

## 3. `202612181000030000_lore_import_sources`

### `world_lore_import_sources`

| column | type | notes |
|---|---|---|
| `id` | `UUID PRIMARY KEY` | |
| `world_id` | `UUID NOT NULL` → `worlds` `ON DELETE CASCADE` | |
| `source` | `TEXT NOT NULL` | the assistant's label for the wiki |
| `path` | `TEXT NOT NULL` | normalised: no locale prefix, no `#`, no trailing `/` |
| `lore_entry_id` | `UUID NULL` → entries `ON DELETE CASCADE` | |
| `session_recap_id` | `UUID NULL` → `world_session_recaps` `ON DELETE CASCADE` | |
| `imported_revision_id` | `UUID NULL` | the entry revision the import last wrote |
| `imported_at` | `TIMESTAMP NOT NULL` | the recap's `updated_at` the import last wrote |
| `created_by`, `updated_by` | `UUID` → `users` `ON DELETE SET NULL` | a re-run or link resolution sets `updated_by` |
| `created_at`, `updated_at` | `TIMESTAMPTZ NOT NULL DEFAULT now()` | |

Checks: exactly one of `lore_entry_id`, `session_recap_id`. Unique
`(world_id, source, path)`.

**Re-run rule** (FR-027): an entry is the import's own while
`world_lore_entries.current_revision_id = imported_revision_id`; a recap
while `updated_at = imported_at`.

## Derived (never stored)

- **Link proposal** (R5): `{sourceEntryId, expectedRevisionId, targetEntryId,
  words, sentence}`.
- **Graph** (R7): visible entries and visible relationships for one reader.

## Lore event payloads

See [contracts/world-events.md](contracts/world-events.md).
