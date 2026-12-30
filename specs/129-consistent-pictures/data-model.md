# Data model: spec 129

One migration, `202612271000010000_picture_references`. All new tables carry
`created_at`, `updated_at`, `created_by`, `updated_by`.

## `actor_reference_sheets`

| Column | Notes |
|---|---|
| `actor_id` | PK, FK `world_actors` ON DELETE CASCADE: one per actor (FR-001) |
| `subject` | short description, 1–120 characters (FR-007) |
| `current_version_id` | FK versions, null once removed |

## `lore_place_views`

| Column | Notes |
|---|---|
| `id` | PK |
| `lore_entry_id` | FK, ON DELETE CASCADE |
| `name` | 1–80 characters, unique per entry ignoring case |
| `words` | 1–2000 characters |
| `position` | unique per entry, deferrable; 0 is the suggested view |
| `current_version_id` | FK versions, null until a picture is approved |

At most 12 per entry, checked under a lock on the entry row. Rows survive a
change of the entry's kind and are offered only while it is `location`.

## `picture_reference_versions`

| Column | Notes |
|---|---|
| `id` | PK; the moderation entity id, entity type `picture_reference` |
| `world_id` | FK, ON DELETE CASCADE |
| `actor_id` / `view_id` | exactly one set; FK, ON DELETE CASCADE |
| `version` | counts from 1 per owner |
| `object_key`, `width`, `height`, `byte_size` | stored WebP; several rows may name one object (research R8) |
| `subject`, `words` | as they were when approved; `words` null for an uploaded picture |
| `superseded_at`, `removed_at`, `object_deleted_at` | see states |

**States**: current → superseded (a newer one approved) → object swept;
current or superseded → removed. A version taken down keeps its row and
cannot be used. Only a current, visible version can be named in a new
request.

## `picture_reference_orphans`

`object_key` (PK) and `created_at` only. A trigger adds the object of every
version row deleted with its character, view, entry or world; the sweep
deletes the object once no version names it (FR-033), then the row.

## `picture_reference_links`

A one-fetch link to an approved picture (`pictureReferenceLink`), as
`image_candidate_links` is to a waiting one: `id`, `token_hash` (unique),
`version_id` (ON DELETE CASCADE), `user_id`, `connection_id`, `expires_at`
(ten minutes), `used_at`, audit columns. The rights are checked again when it
is fetched.

## `image_generation_references`

| Column | Notes |
|---|---|
| `job_id`, `position` | PK; FK job ON DELETE CASCADE; position 1–4 is the "image N" of the wording |
| `kind` | `sheet`, `view` or `portrait` |
| `version_id` | FK versions ON DELETE SET NULL; for `sheet` and `view` |
| `portrait_asset_id` | for `portrait` only (research R10) |
| `version` | the number, kept if the version row goes |

At most three `sheet` rows and one `view` per job, or one `portrait` alone.
No name is kept: a name is read from the owner, for those who may change it
(FR-030).

## Changes to existing tables

- `local_ai_keys.reported_references`: null, `supported` or `unsupported`.
- `image_generation_jobs`:
  - `painted_prompt` text, null for a job whose words go unchanged;
  - `subject` text, for `actor_sheet` jobs;
  - `target_kind` also `actor_sheet`, `place_view`, both with no role;
  - `asset_kind` also `reference` (`asset_id` is the version);
  - `reason_code` also `reference_unavailable`.
- `image_upload_tickets`: `target_kind` also `actor_sheet`, `place_view`;
  `subject` text for `actor_sheet`.

The down migration deletes rows using the new values, then restores the old
checks.
